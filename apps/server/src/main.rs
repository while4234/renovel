use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use renovel_storage::Storage;
use runtime_contracts::HostKind;
use runtime_core::RuntimeService;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind = env::var("RENOVEL_BIND")
        .unwrap_or_else(|_| "127.0.0.1:4317".to_owned())
        .parse::<SocketAddr>()?;

    let data_dir = env::var_os("RENOVEL_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("renovel-web"));
    let storage = Arc::new(Storage::open(
        data_dir.join("renovel.db"),
        data_dir.join("blobs"),
    )?);
    let allowed_origin =
        env::var("RENOVEL_ALLOWED_ORIGIN").unwrap_or_else(|_| format!("http://{bind}"));
    let setup_token = env::var("RENOVEL_SETUP_TOKEN").ok();
    let auth =
        renovel_server::file_auth(data_dir.join("web-auth.json"), allowed_origin, setup_token)?;
    eprintln!("renovel secure web host listening on http://{bind}");
    renovel_server::serve_secure(
        bind,
        RuntimeService::with_storage(HostKind::Web, storage),
        auth,
    )
    .await?;
    Ok(())
}
