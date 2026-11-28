use anyhow::Result;
use bon::Builder;
use embassy_sync::channel::DynamicSender;
use esp_backtrace as _;
use esp_hal::Async;
use roasted_types::zippy::ZippyAction;

use crate::configuration::MAX_BUFFER_SIZE;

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

async fn run(mut rw: UartCli) -> Result<()> {
    let mut rbuf = [0u8; MAX_BUFFER_SIZE];
    loop {
        let r = embedded_io_async::Read::read(&mut rw.uart_rx, &mut rbuf).await;
        match r {
            Ok(len) => {
                let action = decode_action(&rbuf[..len])?;
                rw.tx.send(action).await;
            }
            #[allow(unreachable_patterns)]
            Err(e) => tracing::warn!(error = ?e, "UART receive failed"),
        }
    }
}

fn decode_action(rbuf: &[u8]) -> Result<ZippyAction> {
    let mut action_buffer: heapless::Vec<_, MAX_BUFFER_SIZE> = heapless::Vec::new();
    action_buffer.extend_from_slice(rbuf)?;
    let action: ZippyAction = postcard::from_bytes_cobs(action_buffer.as_mut_slice())?;
    Ok(action)
}
