//! 只覆盖所需字段类型的 Protobuf 编解码。

// ---------- 极简 Protobuf Wire 编解码（零第三方依赖） ----------

pub fn push_varint(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let byte = (val & 0x7F) as u8;
        val >>= 7;
        if val == 0 {
            buf.push(byte);
            break;
        }
        buf.push(byte | 0x80);
    }
}

pub fn push_tag(buf: &mut Vec<u8>, field: u32, wire_type: u8) {
    push_varint(buf, ((field as u64) << 3) | (wire_type as u64));
}

pub fn push_bytes_field(buf: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    push_tag(buf, field, 2);
    push_varint(buf, bytes.len() as u64);
    buf.extend_from_slice(bytes);
}

pub struct PbReader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> PbReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn read_varint(&mut self) -> Option<u64> {
        let mut result = 0u64;
        let mut shift = 0u32;
        while self.pos < self.data.len() && shift < 64 {
            let b = self.data[self.pos];
            self.pos += 1;
            result |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                return Some(result);
            }
            shift += 7;
        }
        None
    }

    pub fn next_tag(&mut self) -> Option<(u32, u8)> {
        if self.pos >= self.data.len() {
            return None;
        }
        let key = self.read_varint()?;
        Some(((key >> 3) as u32, (key & 7) as u8))
    }

    pub fn read_bytes(&mut self) -> Option<&'a [u8]> {
        let len = self.read_varint()? as usize;
        let end = self.pos.checked_add(len)?;
        if end > self.data.len() {
            return None;
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Some(slice)
    }

    pub fn read_f32(&mut self) -> Option<f32> {
        let end = self.pos.checked_add(4)?;
        if end > self.data.len() {
            return None;
        }
        let bytes: [u8; 4] = self.data[self.pos..end].try_into().ok()?;
        self.pos = end;
        Some(f32::from_le_bytes(bytes))
    }

    pub fn read_f64(&mut self) -> Option<f64> {
        let end = self.pos.checked_add(8)?;
        if end > self.data.len() {
            return None;
        }
        let bytes: [u8; 8] = self.data[self.pos..end].try_into().ok()?;
        self.pos = end;
        Some(f64::from_le_bytes(bytes))
    }

    pub fn skip(&mut self, wire_type: u8) -> Option<()> {
        match wire_type {
            0 => {
                self.read_varint()?;
                Some(())
            }
            1 => {
                self.pos = self.pos.checked_add(8)?;
                (self.pos <= self.data.len()).then_some(())
            }
            2 => {
                self.read_bytes()?;
                Some(())
            }
            5 => {
                self.pos = self.pos.checked_add(4)?;
                (self.pos <= self.data.len()).then_some(())
            }
            _ => None,
        }
    }
}

pub fn peek_varint_field(data: &[u8], target_field: u32) -> Option<u64> {
    let mut r = PbReader::new(data);
    while let Some((field, wire)) = r.next_tag() {
        if field == target_field && wire == 0 {
            return r.read_varint();
        }
        r.skip(wire)?;
    }
    None
}
