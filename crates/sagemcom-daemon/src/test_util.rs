// SPDX-License-Identifier: MIT

//! Capture the process log lines in a unit test.
//!
//! [`CaptureWriter`] buffers every formatted event, and [`capture_logs`] installs a
//! subscriber for it on the current thread. A test that asserts on an `info!` line
//! reads the buffer with [`CaptureWriter::text`].

use std::io;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;

/// Capture the process log lines into one shared buffer.
#[derive(Debug, Clone, Default)]
pub(crate) struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for CaptureWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .expect("the capture lock is not poisoned")
            .extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CaptureWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl CaptureWriter {
    /// Return the captured bytes as text.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("the capture lock is not poisoned"))
            .into_owned()
    }
}

/// Install one capturing subscriber on the current thread.
pub(crate) fn capture_logs() -> (CaptureWriter, tracing::subscriber::DefaultGuard) {
    let writer = CaptureWriter::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .finish();
    (writer, tracing::subscriber::set_default(subscriber))
}
