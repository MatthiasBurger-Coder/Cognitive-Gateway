//! Bounded newline framing. No application or policy semantics live here.
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    Io,
    Frame,
    Limit,
    Timeout,
}

impl TransportError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Io => "CG_TRANSPORT_IO",
            Self::Frame => "CG_TRANSPORT_FRAME",
            Self::Limit => "CG_LIMIT_EXCEEDED",
            Self::Timeout => "CG_TRANSPORT_TIMEOUT",
        }
    }
}

/// Replaceable transport boundary; implementations must honor the supplied deadline.
pub trait Transport {
    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, TransportError>;
    fn send(&mut self, frame: Vec<u8>, timeout: Duration) -> Result<(), TransportError>;
}

/// Private parent/child pipes only. Worker queues contain at most one frame.
/// Workers are detached: blocked OS reads/writes cannot prevent process shutdown.
pub struct StdioTransport {
    incoming: Receiver<Result<Option<Vec<u8>>, TransportError>>,
    outgoing: Option<SyncSender<PendingWrite>>,
    max_outbound_frame_bytes: usize,
}

struct PendingWrite {
    frame: Vec<u8>,
    deadline: Instant,
    ack: SyncSender<Result<(), TransportError>>,
}

fn observe_ack(
    result: Result<(), TransportError>,
    deadline: Instant,
    observed: Instant,
) -> Result<(), TransportError> {
    if observed >= deadline {
        return Err(TransportError::Timeout);
    }
    result
}

pub fn read_frame(
    reader: &mut impl BufRead,
    max: usize,
) -> Result<Option<Vec<u8>>, TransportError> {
    if max == 0 {
        return Err(TransportError::Limit);
    }
    let mut frame = Vec::new();
    reader
        .take(max as u64)
        .read_until(b'\n', &mut frame)
        .map_err(|_| TransportError::Io)?;
    if frame.is_empty() {
        return Ok(None);
    }
    if frame.len() == max && frame.last() != Some(&b'\n') {
        return Err(TransportError::Limit);
    }
    if frame.pop() != Some(b'\n') {
        return Err(TransportError::Frame);
    }
    Ok(Some(frame))
}

impl StdioTransport {
    pub fn new(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
        max_frame: usize,
    ) -> Self {
        Self::with_limits(input, output, max_frame, max_frame)
    }

    pub fn with_limits(
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
        max_inbound_frame_bytes: usize,
        max_outbound_frame_bytes: usize,
    ) -> Self {
        let (incoming_tx, incoming) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(input);
            loop {
                let frame = read_frame(&mut reader, max_inbound_frame_bytes);
                let terminal = !matches!(frame, Ok(Some(_)));
                if incoming_tx.send(frame).is_err() || terminal {
                    break;
                }
            }
        });
        let (outgoing, output_rx) = mpsc::sync_channel::<PendingWrite>(1);
        std::thread::spawn(move || {
            let mut writer = output;
            while let Ok(PendingWrite {
                frame,
                deadline,
                ack,
            }) = output_rx.recv()
            {
                if Instant::now() >= deadline {
                    let _ = ack.send(Err(TransportError::Timeout));
                    break;
                }
                let result = writer
                    .write_all(&frame)
                    .and_then(|()| writer.write_all(b"\n"))
                    .and_then(|()| writer.flush())
                    .map_err(|_| TransportError::Io);
                let terminal = result.is_err();
                if ack.send(result).is_err() || terminal {
                    break;
                }
            }
        });
        Self {
            incoming,
            outgoing: Some(outgoing),
            max_outbound_frame_bytes,
        }
    }
}

fn channel_error(error: mpsc::RecvTimeoutError) -> TransportError {
    match error {
        mpsc::RecvTimeoutError::Timeout => TransportError::Timeout,
        mpsc::RecvTimeoutError::Disconnected => TransportError::Io,
    }
}

impl Transport for StdioTransport {
    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, TransportError> {
        self.incoming.recv_timeout(timeout).map_err(channel_error)?
    }
    fn send(&mut self, frame: Vec<u8>, timeout: Duration) -> Result<(), TransportError> {
        if frame.len().saturating_add(1) > self.max_outbound_frame_bytes {
            return Err(TransportError::Limit);
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(TransportError::Limit)?;
        // Restore the writer only on a timely ACK. No later operation may
        // follow a partial write or consume this attempt's late reply.
        let outgoing = self.outgoing.take().ok_or(TransportError::Io)?;
        let (ack, reply) = mpsc::sync_channel(1);
        outgoing
            .try_send(PendingWrite {
                frame,
                deadline,
                ack,
            })
            .map_err(|_| TransportError::Io)?;
        let result = reply
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| Err(channel_error(error)));
        observe_ack(result, deadline, Instant::now())?;
        self.outgoing = Some(outgoing);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_strictly_pre_deadline_ack_is_accepted() {
        let tick = Duration::from_nanos(1);
        let deadline = Instant::now() + tick;
        assert_eq!(observe_ack(Ok(()), deadline, deadline - tick), Ok(()));
        for observed in [deadline, deadline + tick] {
            assert_eq!(
                observe_ack(Ok(()), deadline, observed),
                Err(TransportError::Timeout)
            );
        }
    }

    #[test]
    fn late_or_dropped_ack_fences_writer_until_reconnect() {
        for late in [true, false] {
            let (outgoing, pending) = mpsc::sync_channel::<PendingWrite>(1);
            let mut wire = StdioTransport {
                incoming: mpsc::channel().1,
                outgoing: Some(outgoing),
                max_outbound_frame_bytes: 32,
            };
            let wait = Duration::from_secs(2);
            if late {
                assert_eq!(
                    wire.send(vec![1], Duration::ZERO),
                    Err(TransportError::Timeout)
                );
                let attempt = pending.try_recv().unwrap();
                assert!(attempt.ack.send(Ok(())).is_err());
            } else {
                let worker = std::thread::spawn(move || {
                    drop(pending.recv_timeout(wait).unwrap());
                    pending
                });
                assert_eq!(wire.send(vec![1], wait), Err(TransportError::Io));
                let pending = worker.join().unwrap();
                assert!(pending.try_recv().is_err());
            }
            assert_eq!(wire.send(vec![2], wait), Err(TransportError::Io));
            let mut fresh = StdioTransport::new(std::io::empty(), std::io::sink(), 32);
            assert_eq!(fresh.send(vec![3], wait), Ok(()));
        }
    }
}
