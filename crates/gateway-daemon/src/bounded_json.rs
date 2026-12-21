/// Stop serialization as soon as a byte limit would be exceeded.
pub(crate) fn encode(value: &impl serde::Serialize, max: usize) -> serde_json::Result<Vec<u8>> {
    struct Buffer {
        bytes: Vec<u8>,
        max: usize,
    }
    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.bytes.len().saturating_add(bytes.len()) > self.max {
                return Err(std::io::ErrorKind::FileTooLarge.into());
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Buffer {
        bytes: Vec::new(),
        max,
    };
    serde_json::to_writer(&mut output, value)?;
    Ok(output.bytes)
}
