//! Das Mikrofon des Rechners. Es ist nur offen, solange [`Open`] lebt.

use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample};

use crate::audio::Tape;
use crate::error::SpeechError;

pub trait Microphone: Send + Sync {
    /// Öffnet das Mikrofon und schreibt auf `tape`, bis das Ergebnis endet.
    fn open(&self, tape: Arc<Tape>) -> Result<Open, SpeechError>;
}

/// Ein offenes Mikrofon. Beim Wegwerfen schließt es sich.
#[derive(Default)]
pub struct Open(Option<(mpsc::Sender<()>, JoinHandle<()>)>);

impl Drop for Open {
    fn drop(&mut self) {
        if let Some((keep, thread)) = self.0.take() {
            drop(keep);
            let _ = thread.join();
        }
    }
}

/// Das Mikrofon, das im System als Standard eingestellt ist.
pub struct SystemMicrophone;

impl Microphone for SystemMicrophone {
    fn open(&self, tape: Arc<Tape>) -> Result<Open, SpeechError> {
        let (keep, until) = mpsc::channel::<()>();
        let (tell, ready) = mpsc::channel();
        // Der Stream darf nicht auf jedem System den Thread wechseln.
        let thread = std::thread::spawn(move || {
            let stream = match listen(&tape) {
                Ok(stream) => stream,
                Err(err) => {
                    let _ = tell.send(Err(err));
                    return;
                }
            };
            let _ = tell.send(Ok(()));
            // Nach Ablauf der Zeit schließt es sich auch ohne Zutun der Oberfläche.
            while !tape.ended()
                && until.recv_timeout(Duration::from_millis(200)) == Err(RecvTimeoutError::Timeout)
            {
            }
            drop(stream);
        });
        let open = Open(Some((keep, thread)));
        ready
            .recv()
            .unwrap_or_else(|_| Err(SpeechError::Microphone("Abgebrochen".into())))?;
        Ok(open)
    }
}

fn listen(tape: &Arc<Tape>) -> Result<cpal::Stream, SpeechError> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(SpeechError::NoMicrophone)?;
    let config = device.default_input_config().map_err(sort)?;
    tape.set_rate(
        config
            .sample_rate()
            .clamp(crate::audio::MIN_RATE, crate::audio::MAX_RATE),
    );
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, &config, tape),
        SampleFormat::F64 => stream::<f64>(&device, &config, tape),
        SampleFormat::I8 => stream::<i8>(&device, &config, tape),
        SampleFormat::I16 => stream::<i16>(&device, &config, tape),
        SampleFormat::I24 => stream::<cpal::I24>(&device, &config, tape),
        SampleFormat::I32 => stream::<i32>(&device, &config, tape),
        SampleFormat::U8 => stream::<u8>(&device, &config, tape),
        SampleFormat::U16 => stream::<u16>(&device, &config, tape),
        SampleFormat::U32 => stream::<u32>(&device, &config, tape),
        other => return Err(SpeechError::Microphone(format!("Format {other}"))),
    }
    .map_err(sort)?;
    stream.play().map_err(sort)?;
    Ok(stream)
}

fn stream<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    tape: &Arc<Tape>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels());
    let (sound, trouble) = (Arc::clone(tape), Arc::clone(tape));
    device.build_input_stream(
        config.config(),
        move |data: &[T], _: &_| {
            sound.push(data.iter().map(|s| f32::from_sample(*s)), channels);
        },
        move |err| {
            // Der Rest sind Hinweise, die Aufnahme läuft weiter.
            if matches!(
                err.kind(),
                ErrorKind::DeviceNotAvailable
                    | ErrorKind::HostUnavailable
                    | ErrorKind::PermissionDenied
                    | ErrorKind::StreamInvalidated
            ) {
                trouble.mark_broken();
            }
        },
        None,
    )
}

fn sort(err: cpal::Error) -> SpeechError {
    match err.kind() {
        ErrorKind::PermissionDenied => SpeechError::Denied,
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => SpeechError::NoMicrophone,
        _ => SpeechError::Microphone(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_grund_bekommt_seinen_satz() {
        let err = |kind: ErrorKind| sort(kind.into());
        assert_eq!(err(ErrorKind::PermissionDenied), SpeechError::Denied);
        assert_eq!(
            err(ErrorKind::DeviceNotAvailable),
            SpeechError::NoMicrophone
        );
        assert!(matches!(
            err(ErrorKind::DeviceBusy),
            SpeechError::Microphone(_)
        ));
    }
}
