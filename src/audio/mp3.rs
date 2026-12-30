use super::file::Handle;

const SCAN: usize = 4096;

#[derive(Clone, Debug)]
pub struct Index {
    first: u64,
    length: u64,
    table: Option<Table>,
}

#[derive(Clone, Debug)]
struct Table {
    start: u64,
    bytes: u64,
    points: [u8; 100],
}

impl Index {
    pub fn read(file: &Handle) -> Option<Self> {
        let mut start = 0;
        let mut tag = [0; 10];
        while file.peek(start, &mut tag) && tag.starts_with(b"ID3") {
            let size = tag[6..]
                .iter()
                .fold(0, |size, byte| size << 7 | (byte & 0x7f) as u64);
            let footer = if tag[5] & 0x10 != 0 { 10 } else { 0 };
            start += 10 + size + footer;
        }

        let length = file.length()?;
        let mut buffer = vec![0; SCAN.min(length.checked_sub(start)? as usize)];
        if !file.peek(start, &mut buffer) {
            return None;
        }
        let (offset, frame) = (0..buffer.len())
            .find_map(|offset| Some((offset, Frame::parse(buffer.get(offset..offset + 4)?)?)))?;
        let start = start + offset as u64;
        let info = buffer.get(offset + 4 + frame.side_info..).unwrap_or(&[]);
        let tagged = info.starts_with(b"Xing") || info.starts_with(b"Info");
        Some(Self {
            first: start + if tagged { frame.size } else { 0 },
            length,
            table: info
                .starts_with(b"Xing")
                .then(|| Table::parse(info, start))
                .flatten(),
        })
    }

    pub fn byte_at(&self, fraction: f64) -> u64 {
        let fraction = fraction.clamp(0., 1.);
        match &self.table {
            Some(table) => table.byte_at(fraction).clamp(self.first, self.length),
            None => self.first + (fraction * self.audio_length()) as u64,
        }
    }

    pub fn linear_fraction(&self, byte: u64) -> f64 {
        byte.saturating_sub(self.first) as f64 / self.audio_length()
    }

    fn audio_length(&self) -> f64 {
        self.length.saturating_sub(self.first).max(1) as f64
    }
}

impl Table {
    fn parse(info: &[u8], start: u64) -> Option<Self> {
        let number = |offset: usize| {
            let bytes = info.get(offset..offset + 4)?;
            Some(u32::from_be_bytes(bytes.try_into().ok()?))
        };
        if number(4)? & 0b111 != 0b111 {
            return None;
        }
        Some(Self {
            start,
            bytes: number(12)? as u64,
            points: info.get(16..116)?.try_into().ok()?,
        })
    }

    fn byte_at(&self, fraction: f64) -> u64 {
        let percent = fraction * 100.;
        let index = (percent as usize).min(99);
        let low = self.points[index] as f64;
        let high = self.points.get(index + 1).map_or(256., |next| *next as f64);
        let point = low + (high - low) * (percent - index as f64);
        self.start + (point / 256. * self.bytes as f64) as u64
    }
}

struct Frame {
    size: u64,
    side_info: usize,
}

impl Frame {
    fn parse(header: &[u8]) -> Option<Self> {
        const MPEG1: [u64; 14] = [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ];
        const MPEG2: [u64; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

        let layer_three = header[1] & 0b110 == 0b010;
        if header[0] != 0xff || header[1] & 0xe0 != 0xe0 || !layer_three {
            return None;
        }
        let (rates, divisor, slots) = match header[1] >> 3 & 0b11 {
            0b11 => (MPEG1, 1, 144),
            0b10 => (MPEG2, 2, 72),
            0b00 => (MPEG2, 4, 72),
            _ => return None,
        };
        let bitrate = *rates.get((header[2] >> 4).checked_sub(1)? as usize)?;
        let rate = [44_100, 48_000, 32_000].get((header[2] >> 2 & 0b11) as usize)? / divisor;
        let padding = (header[2] >> 1 & 1) as u64;
        let mono = header[3] >> 6 == 0b11;
        Some(Self {
            size: slots * bitrate * 1000 / rate + padding,
            side_info: match (divisor == 1, mono) {
                (true, false) => 32,
                (false, true) => 9,
                _ => 17,
            },
        })
    }
}
