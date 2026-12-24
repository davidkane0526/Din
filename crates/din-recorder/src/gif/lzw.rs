//! GIF 变长 LZW 压缩。

use std::collections::HashMap;
use std::io::{self, Write};

/// 标准 GIF LZW 编码器（变长码字 9..=12 bit，按 255 字节子块输出）
pub fn write_lzw_subblocks<W: Write>(w: &mut W, indices: &[u8]) -> io::Result<()> {
    const CLEAR_CODE: u16 = 256;
    const EOI_CODE: u16 = 257;
    const MAX_CODE: u16 = 4095;

    let mut bit_buf: u32 = 0;
    let mut bit_count: u8 = 0;
    let mut block = Vec::with_capacity(255);

    let flush_block = |w: &mut W, block: &mut Vec<u8>| -> io::Result<()> {
        if !block.is_empty() {
            w.write_all(&[block.len() as u8])?;
            w.write_all(block)?;
            block.clear();
        }
        Ok(())
    };

    let mut emit = |w: &mut W, code: u16, code_size: u8| -> io::Result<()> {
        bit_buf |= (code as u32) << bit_count;
        bit_count += code_size;
        while bit_count >= 8 {
            block.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_count -= 8;
            if block.len() == 255 {
                flush_block(w, &mut block)?;
            }
        }
        Ok(())
    };

    let mut dict: HashMap<u32, u16> = HashMap::with_capacity(4096);
    let mut next_code: u16 = 258;
    let mut code_size: u8 = 9;

    emit(w, CLEAR_CODE, code_size)?;

    if let Some((&first, rest)) = indices.split_first() {
        let mut prefix = first as u16;
        for &byte in rest {
            let key = ((prefix as u32) << 8) | byte as u32;
            if let Some(&found) = dict.get(&key) {
                prefix = found;
            } else {
                emit(w, prefix, code_size)?;
                if next_code <= MAX_CODE {
                    dict.insert(key, next_code);
                    if next_code == (1u16 << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                    next_code += 1;
                } else {
                    emit(w, CLEAR_CODE, code_size)?;
                    dict.clear();
                    next_code = 258;
                    code_size = 9;
                }
                prefix = byte as u16;
            }
        }
        emit(w, prefix, code_size)?;
    }

    emit(w, EOI_CODE, code_size)?;
    if bit_count > 0 {
        block.push((bit_buf & 0xFF) as u8);
    }
    flush_block(w, &mut block)?;
    Ok(())
}
