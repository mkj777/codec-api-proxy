use std::io::{self, Read, Write};

use bytes::Bytes;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use hyper::StatusCode;
use serde_json::{Value, json};

const WORTH_PACKING: usize = 1024;
const LARGEST: u64 = 32 << 20;

/// A JSON answer, packed with gzip once it is large enough for that to pay off.
#[derive(Clone, Debug)]
pub struct Answer {
    pub status: StatusCode,
    pub body: Bytes,
    pub is_packed: bool,
}

impl Answer {
    pub fn new(status: StatusCode, body: Vec<u8>) -> Self {
        if body.len() < WORTH_PACKING {
            return Self {
                status,
                body: body.into(),
                is_packed: false,
            };
        }
        let mut packer = GzEncoder::new(Vec::with_capacity(body.len() / 4), Compression::new(5));
        match packer.write_all(&body).and_then(|()| packer.finish()) {
            Ok(packed) => Self {
                status,
                body: packed.into(),
                is_packed: true,
            },
            Err(_) => Self {
                status,
                body: body.into(),
                is_packed: false,
            },
        }
    }

    pub fn json(status: StatusCode, value: &Value) -> Self {
        Self::new(status, value.to_string().into_bytes())
    }

    pub fn error(status: StatusCode, message: &str) -> Self {
        Self::json(status, &json!({ "error": message }))
    }

    pub fn plain(&self) -> io::Result<Vec<u8>> {
        if !self.is_packed {
            return Ok(self.body.to_vec());
        }
        let mut plain = Vec::with_capacity(self.body.len() * 5);
        GzDecoder::new(&self.body[..]).take(LARGEST).read_to_end(&mut plain)?;
        Ok(plain)
    }
}
