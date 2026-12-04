use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::Sleep;

enum WritePhase {
    Init,
    DrainingChunks {
        chunks: Vec<Vec<u8>>,
        chunk_idx: usize,
        offset_in_chunk: usize,
        sleep: Option<Pin<Box<Sleep>>>,
        original_len: usize,
    },
    PassThrough,
}

/// Лёгкая обёртка над `TcpStream`, фрагментирующая самый первый TLS-пакет (`ClientHello`, 0x16)
/// на несколько валидных RFC 8446 TLS-записей с короткими паузами и `TCP_NODELAY`.
/// Это разрезает SNI на уровне TCP/TLS-записей без нарушения стандарта и обходит DPI/ТСПУ.
pub struct FragmentedTlsStream {
    inner: TcpStream,
    phase: WritePhase,
}

impl FragmentedTlsStream {
    pub fn new(inner: TcpStream) -> Self {
        let _ = inner.set_nodelay(true);
        Self {
            inner,
            phase: WritePhase::Init,
        }
    }
}

fn split_client_hello_into_tls_records(buf: &[u8]) -> Option<Vec<Vec<u8>>> {
    if buf.len() <= 5 || buf[0] != 0x16 {
        return None;
    }

    let ver_major = buf[1];
    let ver_minor = buf[2];
    let record_len = u16::from_be_bytes([buf[3], buf[4]]) as usize;

    // Не трогаем слишком короткие записи или неполный буфер.
    if record_len <= 24 || 5 + record_len > buf.len() {
        return None;
    }

    let payload = &buf[5..5 + record_len];
    let trailing = &buf[5 + record_len..];

    let mut chunks = Vec::new();

    // Первая TLS-запись — всего 2 байта payload, чтобы сдвинуть парсер DPI.
    let first_len = 2.min(payload.len());
    let mut first_rec = Vec::with_capacity(5 + first_len);
    first_rec.extend_from_slice(&[
        0x16,
        ver_major,
        ver_minor,
        ((first_len >> 8) & 0xff) as u8,
        (first_len & 0xff) as u8,
    ]);
    first_rec.extend_from_slice(&payload[..first_len]);
    chunks.push(first_rec);

    // Оставшийся payload режем на куски по 28 байт — гарантированно дробит поле SNI.
    for slice in payload[first_len..].chunks(28) {
        let len = slice.len();
        let mut rec = Vec::with_capacity(5 + len);
        rec.extend_from_slice(&[
            0x16,
            ver_major,
            ver_minor,
            ((len >> 8) & 0xff) as u8,
            (len & 0xff) as u8,
        ]);
        rec.extend_from_slice(slice);
        chunks.push(rec);
    }

    if !trailing.is_empty() {
        chunks.push(trailing.to_vec());
    }

    Some(chunks)
}

impl AsyncRead for FragmentedTlsStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for FragmentedTlsStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();

        if let WritePhase::Init = this.phase {
            if let Some(chunks) = split_client_hello_into_tls_records(buf) {
                this.phase = WritePhase::DrainingChunks {
                    chunks,
                    chunk_idx: 0,
                    offset_in_chunk: 0,
                    sleep: None,
                    original_len: buf.len(),
                };
            } else {
                this.phase = WritePhase::PassThrough;
            }
        }

        loop {
            match &mut this.phase {
                WritePhase::Init => unreachable!(),
                WritePhase::PassThrough => {
                    return Pin::new(&mut this.inner).poll_write(cx, buf);
                }
                WritePhase::DrainingChunks {
                    chunks,
                    chunk_idx,
                    offset_in_chunk,
                    sleep,
                    original_len,
                } => {
                    if let Some(delay) = sleep {
                        match delay.as_mut().poll(cx) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(()) => {
                                *sleep = None;
                            }
                        }
                    }

                    while *chunk_idx < chunks.len() {
                        let chunk = &chunks[*chunk_idx];
                        while *offset_in_chunk < chunk.len() {
                            match Pin::new(&mut this.inner)
                                .poll_write(cx, &chunk[*offset_in_chunk..])
                            {
                                Poll::Pending => return Poll::Pending,
                                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                                Poll::Ready(Ok(0)) => {
                                    return Poll::Ready(Err(io::Error::new(
                                        io::ErrorKind::WriteZero,
                                        "TCP-соединение закрыто при отправке фрагментированного ClientHello",
                                    )));
                                }
                                Poll::Ready(Ok(n)) => {
                                    *offset_in_chunk += n;
                                }
                            }
                        }

                        *chunk_idx += 1;
                        *offset_in_chunk = 0;

                        // Пауза 8 мс между фрагментами TLS-записи, чтобы ушли отдельными TCP-сегментами.
                        if *chunk_idx < chunks.len() {
                            *sleep = Some(Box::pin(tokio::time::sleep(Duration::from_millis(8))));
                            break;
                        }
                    }

                    if *chunk_idx >= chunks.len() {
                        let written = *original_len;
                        this.phase = WritePhase::PassThrough;
                        return Poll::Ready(Ok(written));
                    }
                }
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

struct ParsedHeaders {
    status: u16,
    content_length: Option<usize>,
    is_chunked: bool,
}

fn parse_http_headers(header_bytes: &[u8]) -> Result<ParsedHeaders, String> {
    let header_str = String::from_utf8_lossy(header_bytes);
    let mut lines = header_str.split("\r\n");

    let status_line = lines
        .next()
        .ok_or_else(|| "Пустой HTTP-ответ сервера".to_string())?;
    let mut parts = status_line.split_whitespace();
    let _proto = parts.next();
    let status_str = parts
        .next()
        .ok_or_else(|| format!("Некорректная статусная строка HTTP: {}", status_line))?;
    let status = status_str
        .parse::<u16>()
        .map_err(|_| format!("Некорректный HTTP-код ответа: {}", status_str))?;

    let mut content_length = None;
    let mut is_chunked = false;

    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let val_trimmed = val.trim();
            if name_lower == "content-length" {
                if let Ok(len) = val_trimmed.parse::<usize>() {
                    content_length = Some(len);
                }
            } else if name_lower == "transfer-encoding"
                && val_trimmed.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
        }
    }

    Ok(ParsedHeaders {
        status,
        content_length,
        is_chunked,
    })
}

fn try_decode_chunked(body: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let mut out = Vec::new();
    let mut pos = 0;

    loop {
        let Some(rel_crlf) = body[pos..].windows(2).position(|w| w == b"\r\n") else {
            return Ok(None);
        };
        let size_line = std::str::from_utf8(&body[pos..pos + rel_crlf])
            .map_err(|_| "Невалидный размер чанка в Transfer-Encoding: chunked".to_string())?;
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let chunk_size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| format!("Невалидный hex-размер чанка: {}", hex_part))?;

        pos += rel_crlf + 2;

        if chunk_size == 0 {
            if body.len() >= pos + 2 && &body[pos..pos + 2] == b"\r\n" {
                return Ok(Some(out));
            }
            if body[pos..].windows(4).any(|w| w == b"\r\n\r\n") {
                return Ok(Some(out));
            }
            return Ok(None);
        }

        if body.len() < pos + chunk_size + 2 {
            return Ok(None);
        }

        out.extend_from_slice(&body[pos..pos + chunk_size]);
        pos += chunk_size;

        if &body[pos..pos + 2] != b"\r\n" {
            return Err("Отсутствует разделитель CRLF после HTTP-чанка".to_string());
        }
        pos += 2;
    }
}

/// Выполняет минимальный HTTP/1.1 JSON-запрос поверх TLS с фрагментацией ClientHello.
pub async fn http11_json_request(
    ip: IpAddr,
    sni_host: &str,
    port: u16,
    method: &str,
    path_and_query: &str,
    headers: &[(&str, &str)],
    json_body: Option<&str>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let host_owned = sni_host.to_string();
    let method_owned = method.to_string();
    let path_owned = path_and_query.to_string();
    let headers_owned: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let body_owned = json_body.map(|s| s.to_string());

    tokio::time::timeout(timeout, async move {
        let addr = SocketAddr::new(ip, port);
        let tcp = TcpStream::connect(addr)
            .await
            .map_err(|e| format!("Ошибка TCP-подключения к {}: {}", addr, e))?;
        let fragmented = FragmentedTlsStream::new(tcp);

        let root_store = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("Ошибка версий TLS: {}", e))?
        .with_root_certificates(root_store)
        .with_no_client_auth();
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];

        let server_name = rustls::pki_types::ServerName::try_from(host_owned.clone())
            .map_err(|e| format!("Некорректное SNI-имя '{}': {}", host_owned, e))?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
        let mut tls = connector
            .connect(server_name, fragmented)
            .await
            .map_err(|e| format!("Ошибка TLS-рукопожатия ({}): {}", host_owned, e))?;

        let mut req = format!(
            "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept-Encoding: identity\r\n",
            method_owned, path_owned, host_owned
        );
        let mut has_content_type = false;
        for (k, v) in &headers_owned {
            let lower = k.to_ascii_lowercase();
            if lower == "host"
                || lower == "connection"
                || lower == "accept-encoding"
                || lower == "content-length"
            {
                continue;
            }
            if lower == "content-type" {
                has_content_type = true;
            }
            req.push_str(&format!("{}: {}\r\n", k, v));
        }

        if let Some(ref body) = body_owned {
            if !has_content_type {
                req.push_str("Content-Type: application/json\r\n");
            }
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
            req.push_str("\r\n");
            req.push_str(body);
        } else {
            req.push_str("\r\n");
        }

        tls.write_all(req.as_bytes())
            .await
            .map_err(|e| format!("Ошибка отправки HTTP-запроса: {}", e))?;
        tls.flush()
            .await
            .map_err(|e| format!("Ошибка сброса буфера TLS: {}", e))?;

        let mut raw = Vec::with_capacity(8192);
        let mut buf = [0u8; 8192];
        let mut parsed_headers: Option<(usize, ParsedHeaders)> = None;
        let mut eof_reached = false;

        loop {
            match tls.read(&mut buf).await {
                Ok(0) => {
                    eof_reached = true;
                    break;
                }
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                }
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                    eof_reached = true;
                    break;
                }
                Err(e) => {
                    return Err(format!("Ошибка чтения HTTP-ответа по TLS: {}", e));
                }
            }

            if parsed_headers.is_none() {
                if let Some(hdr_end) = find_header_end(&raw) {
                    let hdrs = parse_http_headers(&raw[..hdr_end])?;
                    parsed_headers = Some((hdr_end, hdrs));
                }
            }

            if let Some((hdr_end, ref hdrs)) = parsed_headers {
                let body_slice = &raw[hdr_end + 4..];
                if hdrs.is_chunked {
                    if let Some(_) = try_decode_chunked(body_slice)? {
                        break;
                    }
                } else if let Some(cl) = hdrs.content_length {
                    if body_slice.len() >= cl {
                        break;
                    }
                }
            }
        }

        let (hdr_end, hdrs) = if let Some(pair) = parsed_headers {
            pair
        } else if let Some(end) = find_header_end(&raw) {
            (end, parse_http_headers(&raw[..end])?)
        } else {
            return Err(format!(
                "Неполный HTTP-ответ от {} (получено {} байт, EOF={})",
                host_owned,
                raw.len(),
                eof_reached
            ));
        };

        let body_slice = &raw[hdr_end + 4..];
        let decoded_bytes = if hdrs.is_chunked {
            match try_decode_chunked(body_slice)? {
                Some(b) => b,
                None => {
                    return Err("Обрыв chunked HTTP-ответа до завершающего чанка".to_string());
                }
            }
        } else if let Some(cl) = hdrs.content_length {
            if body_slice.len() < cl {
                return Err(format!(
                    "Неполное тело HTTP-ответа: {} из {} байт",
                    body_slice.len(),
                    cl
                ));
            }
            body_slice[..cl].to_vec()
        } else {
            body_slice.to_vec()
        };

        let body_text = String::from_utf8_lossy(&decoded_bytes).to_string();
        Ok((hdrs.status, body_text))
    })
    .await
    .map_err(|_| format!("Таймаут запроса ({} сек) к {} ({})", timeout.as_secs(), sni_host, ip))?
}
