//! Process-owned activity leases. A UI workflow may span several native workers;
//! neither finishing one request nor hiding the WebView releases the other leases.
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

type Observer = dyn Fn(usize) -> Result<(), String> + Send + Sync;

#[derive(Default)]
struct Activity {
    workers: usize,
    clients: HashSet<String>,
}

pub struct BackgroundWork {
    activity: Mutex<Activity>,
    observer: Box<Observer>,
}

impl Default for BackgroundWork {
    fn default() -> Self {
        Self::new(|_| Ok(()))
    }
}

impl BackgroundWork {
    pub fn new(observer: impl Fn(usize) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self {
            activity: Mutex::new(Activity::default()),
            observer: Box::new(observer),
        }
    }

    pub fn begin(self: &Arc<Self>) -> Result<BackgroundWorkLease, String> {
        let mut activity = self
            .activity
            .lock()
            .map_err(|_| "background activity unavailable")?;
        (self.observer)(activity.workers + activity.clients.len() + 1)?;
        activity.workers += 1;
        Ok(BackgroundWorkLease(Arc::clone(self)))
    }

    pub fn begin_client(&self, id: &str) -> Result<(), String> {
        if id.is_empty() || id.len() > 128 {
            return Err("invalid workflow ID".into());
        }
        let mut activity = self
            .activity
            .lock()
            .map_err(|_| "background activity unavailable")?;
        if !activity.clients.contains(id) {
            (self.observer)(activity.workers + activity.clients.len() + 1)?;
            activity.clients.insert(id.to_owned());
        }
        Ok(())
    }

    pub fn end_client(&self, id: &str) -> Result<(), String> {
        let mut activity = self
            .activity
            .lock()
            .map_err(|_| "background activity unavailable")?;
        activity.clients.remove(id);
        (self.observer)(activity.workers + activity.clients.len())
    }
}

pub struct BackgroundWorkLease(Arc<BackgroundWork>);

impl Drop for BackgroundWorkLease {
    fn drop(&mut self) {
        if let Ok(mut activity) = self.0.activity.lock() {
            activity.workers = activity.workers.saturating_sub(1);
            if let Err(error) = (self.0.observer)(activity.workers + activity.clients.len()) {
                eprintln!("background activity release failed: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_workers_and_workflows_release_only_their_own_leases() {
        let counts = Arc::new(Mutex::new(Vec::new()));
        let recorded = counts.clone();
        let work = Arc::new(BackgroundWork::new(move |n| {
            recorded.lock().unwrap().push(n);
            Ok(())
        }));
        work.begin_client("automatic").unwrap();
        work.begin_client("automatic").unwrap();
        let image = work.begin().unwrap();
        let merge = work.begin().unwrap();
        work.end_client("automatic").unwrap();
        drop(image);
        assert_eq!(*counts.lock().unwrap(), vec![1, 2, 3, 2, 1]);
        drop(merge);
        assert_eq!(counts.lock().unwrap().last(), Some(&0));
    }

    #[test]
    fn start_failure_does_not_leave_an_active_lease() {
        let attempts = Arc::new(Mutex::new(0));
        let observed = attempts.clone();
        let work = Arc::new(BackgroundWork::new(move |n| {
            let mut calls = observed.lock().unwrap();
            *calls += 1;
            if *calls == 1 {
                Err("service refused".into())
            } else {
                assert!(n <= 1);
                Ok(())
            }
        }));
        assert!(work.begin().is_err());
        let lease = work.begin().unwrap();
        drop(lease);
        assert!(work.begin_client("").is_err());
    }
}
