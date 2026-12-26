use std::io::{self, Read, Seek, SeekFrom};

const MAX_MOOV: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Trim {
    pub delay: f64,
    pub end: Option<f64>,
    pub precision: f64,
}

pub fn read_trim(media: &mut (impl Read + Seek + ?Sized)) -> io::Result<Option<Trim>> {
    let trim = match read_moov(media) {
        Ok(moov) => moov.and_then(|moov| parse(&moov)),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => None,
        Err(error) => return Err(error),
    };
    media.seek(SeekFrom::Start(0))?;
    Ok(trim)
}

fn read_moov(media: &mut (impl Read + Seek + ?Sized)) -> io::Result<Option<Vec<u8>>> {
    let mut position = 0u64;
    loop {
        media.seek(SeekFrom::Start(position))?;
        let mut header = [0; 8];
        media.read_exact(&mut header)?;
        let kind = &header[4..];
        if position == 0 && kind != b"ftyp" {
            return Ok(None);
        }
        let mut length = 8;
        let mut size = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
        if size == 1 {
            let mut large = [0; 8];
            media.read_exact(&mut large)?;
            size = u64::from_be_bytes(large);
            length = 16;
        }
        if size < length {
            return Ok(None);
        }
        if kind == b"moov" {
            if size > MAX_MOOV {
                return Ok(None);
            }
            let mut moov = vec![0; (size - length) as usize];
            media.read_exact(&mut moov)?;
            return Ok(Some(moov));
        }
        let Some(next) = position.checked_add(size) else {
            return Ok(None);
        };
        position = next;
    }
}

fn parse(moov: &[u8]) -> Option<Trim> {
    let movie_scale = timescale(child(moov, b"mvhd")?)?;
    let track = boxes(moov)
        .filter(|(kind, _)| *kind == b"trak")
        .map(|(_, track)| track)
        .find(|track| {
            child(track, b"mdia")
                .and_then(|media| child(media, b"hdlr"))
                .and_then(|handler| handler.get(8..12))
                == Some(b"soun")
        })?;
    let media_scale = timescale(child(child(track, b"mdia")?, b"mdhd")?)?;

    edit_list(track, movie_scale, media_scale)
        .filter(|trim| trim.delay > 0.)
        .or_else(|| itunes(moov, media_scale))
}

fn edit_list(track: &[u8], movie_scale: f64, media_scale: f64) -> Option<Trim> {
    let list = child(child(track, b"edts")?, b"elst")?;
    let wide = *list.first()? == 1;
    let count = number(list, 4, 4)?;
    let (width, stride) = if wide { (8, 20) } else { (4, 12) };
    let mut edits = (0..count as usize).map_while(|index| {
        let offset = index.checked_mul(stride)?.checked_add(8)?;
        let duration = number(list, offset, width)?;
        let start = number(list, offset + width, width)?;
        let start = if wide {
            start as i64
        } else {
            start as u32 as i32 as i64
        };
        Some((duration, start))
    });
    let (duration, start) = edits.next()?;
    if start < 0 || edits.next().is_some() {
        return None;
    }
    let delay = start as f64 / media_scale;
    Some(Trim {
        delay,
        end: (duration > 0).then_some(delay + duration as f64 / movie_scale),
        precision: 1. / movie_scale,
    })
}

fn itunes(moov: &[u8], scale: f64) -> Option<Trim> {
    let name = b"iTunSMPB";
    let start = moov.windows(name.len()).position(|part| part == name)? + name.len();
    let data = child(moov.get(start..)?, b"data")?.get(8..)?;
    let mut fields = std::str::from_utf8(data)
        .ok()?
        .split_ascii_whitespace()
        .skip(1)
        .map(|field| u64::from_str_radix(field, 16).ok());
    let delay = fields.next()?? as f64;
    fields.next()??;
    let frames = fields.next()?? as f64;
    Some(Trim {
        delay: delay / scale,
        end: (frames > 0.).then_some((delay + frames) / scale),
        precision: 0.,
    })
}

fn timescale(header: &[u8]) -> Option<f64> {
    let offset = if *header.first()? == 1 { 20 } else { 12 };
    number(header, offset, 4)
        .filter(|scale| *scale > 0)
        .map(|scale| scale as f64)
}

fn number(data: &[u8], offset: usize, width: usize) -> Option<u64> {
    let bytes = data.get(offset..offset.checked_add(width)?)?;
    Some(
        bytes
            .iter()
            .fold(0, |value, byte| value << 8 | *byte as u64),
    )
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(name, _)| *name == kind)
        .map(|(_, body)| body)
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = number(data, 0, 4)? as usize;
        let body = data.get(8..size)?;
        let kind = &data[4..8];
        data = &data[size..];
        Some((kind, body))
    })
}
