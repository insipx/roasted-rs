use std::time::Duration;

use color_eyre::{Result, eyre::bail};
use futures::TryStreamExt;
use roasted_data_streams::zippy::ResponseStream;
use roasted_types::zippy::{ZippyAction, ZippyResponse};
use tokio::io::AsyncWriteExt;
use tokio_serial::SerialPortBuilderExt;

mod actions;
mod args;
mod cobs_stream;

#[tokio::main(flavor = "local")]
async fn main() -> Result<()> {
    color_eyre::install()?;
    let args = args::parse_args()?;
    let args::Args { ref action, .. } = args;

    if action == &ZippyAction::ListPorts {
        actions::list_ports::run()?;
        std::process::exit(0);
    }

    drive(args).await?;

    Ok(())
}

async fn drive(args: args::Args) -> Result<()> {
    let args::Args { device, action } = args;
    let Some(device) = device else { bail!("`device` must be specified with `-d` or `--device`") };

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);
    let mut port = tokio_serial::new(device.to_string_lossy(), 115200)
        .timeout(Duration::from_secs(5))
        .open_native_async()?;

    let mut buffer = [0u8; std::mem::size_of::<ZippyAction>()];
    let frame = postcard::to_slice_cobs(&action, &mut buffer)?;
    port.write_all(frame).await?;
    port.flush().await?;

    let mut s = ResponseStream::new_tokio(port);
    loop {
        tokio::select! {
            response = s.try_next() => {
                if let Some(response) = response? {
                    match response {
                        ZippyResponse::End => break println!("end"),
                        ZippyResponse::ErrorMessage(message) => eprintln!("{message}"),
                        ZippyResponse::Message(message) => println!("{message}"),
                        ZippyResponse::EndListening { .. } => println!("end listening"),
                        ZippyResponse::Die => println!("die")
                    }
                }
            }
            result = &mut shutdown => {
                result?;
                break;
            }
        }
    }

    Ok(())
}
