use anyhow::Result;
use bon::Builder;
use embassy_sync::channel::DynamicSender;
use esp_backtrace as _;
use esp_hal::Async;
use futures_util::TryStreamExt;
use roasted_data_streams::zippy::ActionStream;
use roasted_types::zippy::ZippyAction;

#[derive(Builder)]
pub struct UartCli {
    uart_rx: esp_hal::uart::UartRx<'static, Async>,
    // internal message sender
    tx: DynamicSender<'static, ZippyAction>,
}

#[embassy_executor::task]
pub async fn cli_driver(uart: UartCli) {
    tracing::info!("starting CLI driver");
    if let Err(e) = run(uart).await {
        panic!("CLI Command Task Failed {e:?}");
    }
}

async fn run(rw: UartCli) -> Result<()> {
    let mut actions = ActionStream::new_embedded(rw.uart_rx);
    loop {
        if let Some(action) = actions.try_next().await? {
            rw.tx.send(action).await;
        }
    }
}
