use super::super::head::HeadReader;
use super::*;

/// What a chunked body of `bytes` comes to.
fn chunked(bytes: &[u8]) -> Result<Vec<u8>, BodyFault> {
    let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    let head = HeadReader::default().read(&mut head.as_slice());
    let mut decoder = BodyDecoder::new(false, &head.unwrap().unwrap()).unwrap();
    let mut data = Vec::new();
    decoder.decode(&mut &*bytes, &mut data)?;
    decoder.close()?;
    Ok(data)
}

#[test]
fn a_chunks_line_is_as_long_as_its_limit_and_no_longer() {
    let body = |line: usize| {
        let extension = "e".repeat(line - "2;\r\n".len());
        format!("2;{extension}\r\nxy\r\n0\r\n\r\n").into_bytes()
    };
    assert_eq!(chunked(&body(CHUNK_LINE_LIMIT)), Ok(b"xy".to_vec()));
    assert_eq!(
        chunked(&body(CHUNK_LINE_LIMIT + 1)),
        Err(BodyFault::ChunkLineTooLong)
    );
    let zeros = |line: usize| {
        let zeros = "0".repeat(line - "2\r\n".len());
        format!("{zeros}2\r\nxy\r\n0\r\n\r\n").into_bytes()
    };
    assert_eq!(chunked(&zeros(CHUNK_LINE_LIMIT)), Ok(b"xy".to_vec()));
    assert_eq!(
        chunked(&zeros(CHUNK_LINE_LIMIT + 1)),
        Err(BodyFault::ChunkLineTooLong)
    );
}

#[test]
fn each_chunks_line_has_the_whole_limit() {
    let extension = "e".repeat(CHUNK_LINE_LIMIT - "1;\r\n".len());
    let chunk = format!("1;{extension}\r\nx\r\n");
    let body = format!("{chunk}{chunk}{chunk}0\r\n\r\n");
    assert_eq!(chunked(body.as_bytes()), Ok(b"xxx".to_vec()));
}

#[test]
fn trailers_are_as_long_as_their_limit_and_no_longer() {
    let body = |trailers: usize| {
        let value = "v".repeat(trailers - "A:\r\n\r\n".len());
        format!("0\r\nA:{value}\r\n\r\n").into_bytes()
    };
    let too_long = BodyFault::Trailers(HeadFault::TooLong);
    assert_eq!(chunked(&body(TRAILER_LIMIT)), Ok(vec![]));
    assert_eq!(chunked(&body(TRAILER_LIMIT + 1)), Err(too_long));
}

/// An interim response's head is followed by the next head, whatever its
/// fields say.
#[test]
fn an_interim_response_has_no_body() {
    for status in [100, 103, 199] {
        let head = format!("HTTP/1.1 {status} \r\nContent-Length: 9\r\n\r\n");
        let head = HeadReader::default().read(&mut head.as_bytes());
        let decoder = BodyDecoder::new(false, &head.unwrap().unwrap());
        assert!(decoder.unwrap().is_ended(), "{status}");
    }
}
