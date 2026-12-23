use crate::protobuf::{Message, ProtoError};

const WORKSPACE_FIELD: u32 = 1;
const URI_FIELD: u32 = 1;
const FILE_PREFIX: &str = "file://";

pub fn cwd(blob: &[u8]) -> Result<Option<String>, ProtoError> {
    let message = Message::parse(blob)?;
    let Some(workspace) = message.message(WORKSPACE_FIELD)? else {
        return Ok(None);
    };
    Ok(workspace.string(URI_FIELD)?.and_then(file_uri_path))
}

fn file_uri_path(uri: &str) -> Option<String> {
    let encoded = uri.strip_prefix(FILE_PREFIX)?;
    let path = percent_decode(encoded)?;
    Some(drop_leading_slash_before_drive(path))
}

fn drop_leading_slash_before_drive(path: String) -> String {
    let bytes = path.as_bytes();
    let before_drive =
        bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    if before_drive {
        path[1..].to_owned()
    } else {
        path
    }
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut input = text.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = hex_digit(input.next()?)?;
            let low = hex_digit(input.next()?)?;
            bytes.push(high * 16 + low);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}
