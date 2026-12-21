//! The index and texture records share one raw DEFLATE stream.
//! Feed records to the codec directly so the complete raw archive never needs to coexist with them.

use crate::PreviewError;
use forma_model::EngineError;
use miniz_oxide::{
    DataFormat, MZFlush, MZStatus,
    deflate::core::{
        CompressorOxide, TDEFLFlush, TDEFLStatus, compress_to_output,
        create_comp_flags_from_zip_params,
    },
    inflate::stream::{InflateState, inflate},
};

// Apply the same uncompressed byte budget when publishing and loading a bundle.
const RAW_LIMIT: usize = 128 * 1024 * 1024;

pub(super) struct Encoder {
    written: usize,
    state: CompressorOxide,
    bytes: Vec<u8>,
}

impl Encoder {
    pub(super) fn new() -> Self {
        Self {
            written: 0,
            state: CompressorOxide::new(create_comp_flags_from_zip_params(6, 0, 0)),
            bytes: Vec::new(),
        }
    }

    pub(super) fn write(&mut self, input: &[u8]) -> Result<(), EngineError> {
        let actual = self.written.saturating_add(input.len());
        if actual > RAW_LIMIT {
            return Err(EngineError::Budget {
                kind: "uncompressed preview bytes",
                actual,
                limit: RAW_LIMIT,
            });
        }
        self.push(input, TDEFLFlush::None)?;
        self.written = actual;
        Ok(())
    }

    fn push(&mut self, input: &[u8], flush: TDEFLFlush) -> Result<(), EngineError> {
        let (status, used) = compress_to_output(&mut self.state, input, flush, |chunk| {
            self.bytes.extend_from_slice(chunk);
            true
        });
        if used != input.len()
            || !matches!(
                (flush, status),
                (TDEFLFlush::None, TDEFLStatus::Okay) | (TDEFLFlush::Finish, TDEFLStatus::Done)
            )
        {
            return Err(EngineError::Unavailable("preview compression failed"));
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> Result<Vec<u8>, EngineError> {
        self.push(&[], TDEFLFlush::Finish)?;
        self.bytes.shrink_to_fit();
        Ok(self.bytes)
    }
}

pub(super) struct Decoder<'a> {
    input: &'a [u8],
    state: Box<InflateState>,
    remaining: usize,
    end: bool,
}

impl<'a> Decoder<'a> {
    pub(super) fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            state: InflateState::new_boxed(DataFormat::Raw),
            remaining: RAW_LIMIT,
            end: false,
        }
    }

    fn read(&mut self, output: &mut [u8]) -> Result<usize, PreviewError> {
        while !self.end {
            let result = inflate(&mut self.state, self.input, output, MZFlush::None);
            let status = result.status.map_err(|_| PreviewError::InvalidBundle)?;
            self.input = &self.input[result.bytes_consumed..];
            self.end = status == MZStatus::StreamEnd;
            if result.bytes_written > 0 {
                return Ok(result.bytes_written);
            }
            if !self.end && result.bytes_consumed == 0 {
                return Err(PreviewError::InvalidBundle);
            }
        }
        Ok(0)
    }

    pub(super) fn fill(&mut self, mut output: &mut [u8]) -> Result<(), PreviewError> {
        self.remaining = self
            .remaining
            .checked_sub(output.len())
            .ok_or(PreviewError::InvalidBundle)?;
        while !output.is_empty() {
            let n = self.read(output)?;
            if n == 0 {
                return Err(PreviewError::InvalidBundle);
            }
            output = &mut output[n..];
        }
        Ok(())
    }

    pub(super) fn record(&mut self) -> Result<Vec<u8>, PreviewError> {
        let mut length = [0; 4];
        self.fill(&mut length)?;
        let len = u32::from_le_bytes(length) as usize;
        if len > self.remaining {
            return Err(PreviewError::InvalidBundle);
        }
        // An untrusted length alone must not trigger a large allocation.
        let mut bytes = Vec::new();
        while bytes.len() < len {
            let start = bytes.len();
            bytes.resize((start + 64 * 1024).min(len), 0);
            self.fill(&mut bytes[start..])?;
        }
        Ok(bytes)
    }

    pub(super) fn finish(mut self) -> Result<(), PreviewError> {
        if self.read(&mut [0])? != 0 || !self.input.is_empty() {
            return Err(PreviewError::InvalidBundle);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_over_the_limit_is_rejected_before_compression() {
        let mut encoder = Encoder::new();
        encoder.written = RAW_LIMIT - 2;
        encoder.write(&[1, 2]).unwrap();
        assert!(matches!(
            encoder.write(&[3]),
            Err(EngineError::Budget { actual, limit: RAW_LIMIT, .. }) if actual == RAW_LIMIT + 1
        ));
        let bytes = encoder.finish().unwrap();
        assert_eq!(
            miniz_oxide::inflate::decompress_to_vec(&bytes).unwrap(),
            [1, 2]
        );
    }
}
