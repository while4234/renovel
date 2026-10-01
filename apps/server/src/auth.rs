use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::http::{HeaderMap, header};
use rand_core::OsRng;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const SESSION_COOKIE: &str = "renovel_session";
const SESSION_MAX_AGE_SECONDS: i64 = 60 * 60 * 24 * 14;

#[derive(Clone)]
pub struct WebAuth {
    state: Arc<Mutex<AuthState>>,
    persistence_path: Option<PathBuf>,
    allowed_origin: String,
    setup_token: Option<String>,
}

#[derive(Default)]
struct AuthState {
    credential: Option<CredentialRecord>,
    sessions: HashMap<String, SessionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CredentialRecord {
    password_hash: String,
    created_at: i64,
}

#[derive(Debug, Clone)]
struct SessionRecord {
    csrf_token: String,
    expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthSession {
    pub token: String,
    pub csrf_token: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthStatus {
    pub initialized: bool,
    pub authenticated: bool,
    pub csrf_token: Option<String>,
}

impl WebAuth {
    pub(crate) fn in_memory(allowed_origin: impl Into<String>) -> Self {
        Self {
            state: Arc::new(Mutex::new(AuthState::default())),
            persistence_path: None,
            allowed_origin: allowed_origin.into(),
            setup_token: None,
        }
    }

    pub(crate) fn from_file(
        path: impl Into<PathBuf>,
        allowed_origin: impl Into<String>,
        setup_token: Option<String>,
    ) -> Result<Self, std::io::Error> {
        let path = path.into();
        let credential = load_credential(&path)?;
        Ok(Self {
            state: Arc::new(Mutex::new(AuthState {
                credential,
                sessions: HashMap::new(),
            })),
            persistence_path: Some(path),
            allowed_origin: allowed_origin.into(),
            setup_token,
        })
    }

    pub(crate) fn allowed_origin(&self) -> &str {
        &self.allowed_origin
    }

    pub(crate) fn is_initialized(&self) -> bool {
        self.state
            .lock()
            .expect("web auth mutex")
            .credential
            .is_some()
    }

    pub(crate) fn initialize(
        &self,
        password: &str,
        supplied_setup_token: Option<&str>,
    ) -> Result<(), AuthError> {
        if password.chars().count() < 8 {
            return Err(AuthError::WeakPassword);
        }
        if let Some(expected) = self.setup_token.as_deref()
            && supplied_setup_token != Some(expected)
        {
            return Err(AuthError::SetupTokenRequired);
        }
        let mut state = self.state.lock().expect("web auth mutex");
        if state.credential.is_some() {
            return Err(AuthError::AlreadyInitialized);
        }
        let credential = CredentialRecord {
            password_hash: password_hash(password)?,
            created_at: unix_now(),
        };
        persist_credential(self.persistence_path.as_deref(), &credential)?;
        state.credential = Some(credential);
        Ok(())
    }

    pub(crate) fn login(&self, password: &str) -> Result<AuthSession, AuthError> {
        let mut state = self.state.lock().expect("web auth mutex");
        let credential = state.credential.as_ref().ok_or(AuthError::NotInitialized)?;
        let parsed =
            PasswordHash::new(&credential.password_hash).map_err(|_| AuthError::PasswordHash)?;
        if Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_err()
        {
            return Err(AuthError::InvalidCredentials);
        }
        let token = Uuid::new_v4().simple().to_string();
        let csrf_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let expires_at = unix_now() + SESSION_MAX_AGE_SECONDS;
        state.sessions.insert(
            token.clone(),
            SessionRecord {
                csrf_token: csrf_token.clone(),
                expires_at,
            },
        );
        Ok(AuthSession {
            token,
            csrf_token,
            expires_at,
        })
    }

    pub(crate) fn logout(&self, headers: &HeaderMap) {
        if let Some(token) = session_token(headers) {
            self.state
                .lock()
                .expect("web auth mutex")
                .sessions
                .remove(&token);
        }
    }

    pub(crate) fn session(&self, headers: &HeaderMap) -> Option<AuthSession> {
        let token = session_token(headers)?;
        let mut state = self.state.lock().expect("web auth mutex");
        let session = state.sessions.get(&token)?.clone();
        if session.expires_at <= unix_now() {
            state.sessions.remove(&token);
            return None;
        }
        Some(AuthSession {
            token,
            csrf_token: session.csrf_token,
            expires_at: session.expires_at,
        })
    }

    pub(crate) fn status(&self, headers: &HeaderMap) -> AuthStatus {
        let session = self.session(headers);
        AuthStatus {
            initialized: self.is_initialized(),
            authenticated: session.is_some(),
            csrf_token: session.map(|value| value.csrf_token),
        }
    }

    pub(crate) fn session_cookie(session: &AuthSession, secure: bool) -> String {
        let secure_flag = if secure { "; Secure" } else { "" };
        format!(
            "{SESSION_COOKIE}={}; Max-Age={}; Path=/; HttpOnly; SameSite=Lax{secure_flag}",
            session.token, SESSION_MAX_AGE_SECONDS
        )
    }

    pub(crate) fn clear_cookie(secure: bool) -> String {
        let secure_flag = if secure { "; Secure" } else { "" };
        format!("{SESSION_COOKIE}=; Max-Age=0; Path=/; HttpOnly; SameSite=Lax{secure_flag}")
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum AuthError {
    #[error("a password of at least eight characters is required")]
    WeakPassword,
    #[error("setup token is required")]
    SetupTokenRequired,
    #[error("the single-user account is already initialized")]
    AlreadyInitialized,
    #[error("the single-user account is not initialized")]
    NotInitialized,
    #[error("invalid credentials")]
    InvalidCredentials,
    #[error("password hashing failed")]
    PasswordHash,
    #[error("auth persistence failed: {0}")]
    Persistence(#[from] std::io::Error),
}

fn load_credential(path: &Path) -> Result<Option<CredentialRecord>, std::io::Error> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    let credential = serde_json::from_slice(&bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    Ok(Some(credential))
}

fn persist_credential(path: Option<&Path>, credential: &CredentialRecord) -> Result<(), AuthError> {
    let Some(path) = path else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(credential).map_err(|error| {
        AuthError::Persistence(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            error.to_string(),
        ))
    })?;
    fs::write(&temporary, bytes)?;
    fs::rename(temporary, path)?;
    Ok(())
}

fn password_hash(password: &str) -> Result<String, AuthError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|value| value.to_string())
        .map_err(|_| AuthError::PasswordHash)
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        && let Some(token) = value.strip_prefix("Bearer ")
        && !token.trim().is_empty()
    {
        return Some(token.trim().to_owned());
    }
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    cookie.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == SESSION_COOKIE && !value.is_empty()).then(|| value.to_owned())
    })
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is after unix epoch")
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialization_persists_hash_only_and_sessions_validate() {
        let directory = tempfile::tempdir().expect("directory");
        let path = directory.path().join("web-auth.json");
        let auth = WebAuth::from_file(&path, "http://localhost:5173", Some("setup".to_owned()))
            .expect("auth");
        assert!(!auth.is_initialized());
        assert_eq!(
            auth.initialize("correct horse battery staple", Some("wrong"))
                .expect_err("token")
                .to_string(),
            "setup token is required"
        );
        auth.initialize("correct horse battery staple", Some("setup"))
            .expect("initialize");
        let text = fs::read_to_string(&path).expect("credential file");
        assert!(!text.contains("correct horse"));
        let session = auth.login("correct horse battery staple").expect("login");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {}", session.token).parse().expect("header"),
        );
        assert_eq!(auth.status(&headers).csrf_token, Some(session.csrf_token));
    }
}
