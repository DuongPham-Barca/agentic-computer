use std::io;

use agentic_service_fixture::Fixture;

#[tokio::main]
async fn main() -> io::Result<()> {
    let fixture = Fixture::bind().await?;
    println!("http://{}/", fixture.address()?);
    fixture
        .serve(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
