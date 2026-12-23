use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoError {
    Truncated,
    VarintTooLong,
    BadWireType(u8),
    BadFieldNumber,
    OutOfRange,
    BadUtf8,
}

impl fmt::Display for ProtoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            ProtoError::Truncated => "protobuf field truncated",
            ProtoError::VarintTooLong => "protobuf varint longer than 10 bytes",
            ProtoError::BadWireType(_) => "protobuf wire type not supported",
            ProtoError::BadFieldNumber => "protobuf field number invalid",
            ProtoError::OutOfRange => "protobuf value out of range",
            ProtoError::BadUtf8 => "protobuf string not utf-8",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for ProtoError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
}

impl<'a> Field<'a> {
    fn varint(&self) -> Option<u64> {
        match self {
            Field::Varint(value) => Some(*value),
            Field::Bytes(_) => None,
        }
    }

    fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Field::Bytes(bytes) => Some(bytes),
            Field::Varint(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message<'a> {
    fields: Vec<(u32, Field<'a>)>,
}

impl<'a> Message<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Message<'a>, ProtoError> {
        let mut reader = Reader { bytes, at: 0 };
        let mut fields = Vec::new();
        while !reader.done() {
            let key = reader.varint()?;
            let number = u32::try_from(key >> 3).map_err(|_| ProtoError::BadFieldNumber)?;
            if number == 0 {
                return Err(ProtoError::BadFieldNumber);
            }
            if let Some(field) = reader.field(key & 0b111)? {
                fields.push((number, field));
            }
        }
        Ok(Message { fields })
    }

    fn values(&self, number: u32) -> impl Iterator<Item = &Field<'a>> {
        self.fields
            .iter()
            .filter(move |(found, _)| *found == number)
            .map(|(_, field)| field)
    }

    pub fn varint(&self, number: u32) -> Option<u64> {
        self.values(number).find_map(Field::varint)
    }

    pub fn bytes(&self, number: u32) -> Option<&'a [u8]> {
        self.values(number).find_map(Field::bytes)
    }

    pub fn message(&self, number: u32) -> Result<Option<Message<'a>>, ProtoError> {
        self.bytes(number).map(Message::parse).transpose()
    }

    pub fn string(&self, number: u32) -> Result<Option<&'a str>, ProtoError> {
        self.bytes(number)
            .map(|bytes| std::str::from_utf8(bytes).map_err(|_| ProtoError::BadUtf8))
            .transpose()
    }

    pub fn varints(&self, number: u32) -> Result<Vec<u64>, ProtoError> {
        let mut values = Vec::new();
        for field in self.values(number) {
            match field {
                Field::Varint(value) => values.push(*value),
                Field::Bytes(packed) => push_packed(packed, &mut values)?,
            }
        }
        Ok(values)
    }
}

fn push_packed(packed: &[u8], values: &mut Vec<u64>) -> Result<(), ProtoError> {
    let mut reader = Reader {
        bytes: packed,
        at: 0,
    };
    while !reader.done() {
        values.push(reader.varint()?);
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], ProtoError> {
        let end = self
            .at
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(ProtoError::Truncated)?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn varint(&mut self) -> Result<u64, ProtoError> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = self.take(1)?[0];
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(ProtoError::VarintTooLong)
    }

    fn field(&mut self, wire_type: u64) -> Result<Option<Field<'a>>, ProtoError> {
        match wire_type {
            0 => Ok(Some(Field::Varint(self.varint()?))),
            1 => self.skip(8),
            2 => {
                let len = usize::try_from(self.varint()?).map_err(|_| ProtoError::Truncated)?;
                Ok(Some(Field::Bytes(self.take(len)?)))
            }
            5 => self.skip(4),
            other => Err(ProtoError::BadWireType(other as u8)),
        }
    }

    fn skip(&mut self, len: usize) -> Result<Option<Field<'a>>, ProtoError> {
        self.take(len)?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
