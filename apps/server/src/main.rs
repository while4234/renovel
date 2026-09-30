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
    eprintln!("renovel web host listening on http://{bind}");
    renovel_server::serve(bind, RuntimeService::with_storage(HostKind::Web, storage)).await?;
    Ok(())
}
