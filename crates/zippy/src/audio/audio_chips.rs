use anyhow::{Result, anyhow};
use es7210::{CodecConfig, I2sBits, I2sFormat, MicBias, MicGain};
use es8311::{ClockConfig, Resolution};
use esp_hal::{
    Async,
    i2c::master::I2c,
    i2s::master::{Channels, DataFormat, I2s, I2sRx, I2sTx, TdmConfig},
    peripherals::{DMA_CH0, GPIO12, GPIO13, GPIO14, GPIO15, GPIO16, I2S0},
    time::Rate,
};

use crate::configuration::{ES7210_I2C_ADDRESS, ES8311_I2C_ADDRESS, TCA9555_ADDRESS};

fn tdm_config() -> TdmConfig {
    TdmConfig::new_tdm_philips()
        .with_sample_rate(Rate::from_hz(48_000))
        .with_data_format(DataFormat::Data16Channel16)
        .with_channels(Channels::LEFT)
}

pub(super) fn configure_es7210(i2c: &mut I2c<'_, Async>) -> Result<()> {
    let es7210_codec = es7210::Es7210::new(ES7210_I2C_ADDRESS);
    let cfg = CodecConfig {
        sample_rate_hz: 48_000,
        mclk_ratio: 256,
        i2s_format: I2sFormat::I2S,
        bit_width: I2sBits::Bits16,
        mic_bias: MicBias::V2_55,
        mic_gain: MicGain::Gain18dB,
        tdm_enable: false,
    };
    es7210_codec.config_codec(i2c, &cfg).map_err(|_| anyhow!("es7210 configuration failed"))?;
    Ok(())
}

/// drive the TCA9555_ADDRESS (0x20) address high and make port 1 bit 0 an output
pub(super) async fn configure_tca9555(i2c: &mut I2c<'_, Async>) -> Result<()> {
    i2c.write_async(TCA9555_ADDRESS, &[0x03, 0x01]).await?;
    i2c.write_async(TCA9555_ADDRESS, &[0x07, 0xfe]).await?;
    Ok(())
}

pub(super) fn configure_es8311(i2c: &mut I2c<'_, Async>, volume: u8) -> Result<es8311::Es8311> {
    let es8311_codec = es8311::Es8311::new(ES8311_I2C_ADDRESS);
    let cfg = ClockConfig {
        mclk_inverted: false,
        sclk_inverted: false,
        mclk_from_mclk_pin: true,
        mclk_frequency: 12_288_000,
        sample_frequency: 48_000,
    };
    let mut delay = embassy_time::Delay;
    es8311_codec
        .init(i2c, &cfg, Resolution::Bits16, Resolution::Bits16, &mut delay)
        .map_err(|_| anyhow!("es8311 configuration failed"))?;
    es8311_codec
        .volume_set(i2c, volume, None)
        .map_err(|err| anyhow!("ES8311 Volume setup failed: {err:?}"))?;
    es8311_codec.mute(i2c, false).map_err(|err| anyhow!("ES8311 unmute failed: {err:?}"))?;
    Ok(es8311_codec)
}

// init receiving for audio from I2S bus
pub fn init_rx<'a>(
    i2s: I2S0<'a>,
    dma: DMA_CH0<'a>,
    gpio12: GPIO12<'a>,
    gpio13: GPIO13<'a>,
    gpio14: GPIO14<'a>,
    gpio15: GPIO15<'a>,
) -> Result<I2sRx<'a, Async>> {
    Ok(I2s::new(i2s, dma, tdm_config())?
        .into_async()
        .with_mclk(gpio12)
        .i2s_rx
        .with_bclk(gpio13)
        .with_ws(gpio14)
        .with_din(gpio15)
        .build())
}

// init receiving for audio from I2S bus
pub fn init_tx<'a>(
    i2s: I2S0<'a>,
    dma: DMA_CH0<'a>,
    gpio12: GPIO12<'a>,
    gpio13: GPIO13<'a>,
    gpio14: GPIO14<'a>,
    gpio16: GPIO16<'a>,
) -> Result<I2sTx<'a, Async>> {
    Ok(I2s::new(i2s, dma, tdm_config())?
        .into_async()
        .with_mclk(gpio12)
        .i2s_tx
        .with_bclk(gpio13)
        .with_ws(gpio14)
        .with_dout(gpio16)
        .build())
}
