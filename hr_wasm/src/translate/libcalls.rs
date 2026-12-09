//! Pure `#![no_std]` IEEE-754 floating-point libcalls and Cranelift machine-code
//! relocation patching for the HR-OS WebAssembly JIT (`hr_wasm`).

use cranelift_codegen::{
    binemit::Reloc,
    ir::{ExternalName, LibCall},
    FinalizedMachReloc, FinalizedRelocTarget,
};

#[inline]
fn canonical_nan_f64(bits: u64) -> f64 {
    f64::from_bits(bits | (1u64 << 51))
}

#[inline]
fn canonical_nan_f32(bits: u32) -> f32 {
    f32::from_bits(bits | (1u32 << 22))
}

pub(super) extern "C" fn hr_libcall_trunc_f64(x: f64) -> f64 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f64(bits);
    }
    let sign = bits & (1u64 << 63);
    let abs_bits = bits & !(1u64 << 63);
    let exp = ((abs_bits >> 52) & 0x7ff) as i32 - 1023;
    if exp < 0 {
        return f64::from_bits(sign);
    }
    if exp >= 52 {
        return x;
    }
    let frac_mask = (1u64 << (52 - exp)) - 1;
    f64::from_bits(bits & !frac_mask)
}

pub(super) extern "C" fn hr_libcall_trunc_f32(x: f32) -> f32 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f32(bits);
    }
    let sign = bits & (1u32 << 31);
    let abs_bits = bits & !(1u32 << 31);
    let exp = ((abs_bits >> 23) & 0xff) as i32 - 127;
    if exp < 0 {
        return f32::from_bits(sign);
    }
    if exp >= 23 {
        return x;
    }
    let frac_mask = (1u32 << (23 - exp)) - 1;
    f32::from_bits(bits & !frac_mask)
}

pub(super) extern "C" fn hr_libcall_floor_f64(x: f64) -> f64 {
    if x.is_nan() {
        return canonical_nan_f64(x.to_bits());
    }
    let t = hr_libcall_trunc_f64(x);
    if x < t {
        t - 1.0
    } else {
        t
    }
}

pub(super) extern "C" fn hr_libcall_floor_f32(x: f32) -> f32 {
    if x.is_nan() {
        return canonical_nan_f32(x.to_bits());
    }
    let t = hr_libcall_trunc_f32(x);
    if x < t {
        t - 1.0
    } else {
        t
    }
}

pub(super) extern "C" fn hr_libcall_ceil_f64(x: f64) -> f64 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f64(bits);
    }
    let t = hr_libcall_trunc_f64(x);
    if x > t {
        let r = t + 1.0;
        if r == 0.0 && (bits & (1u64 << 63)) != 0 {
            -0.0
        } else {
            r
        }
    } else {
        t
    }
}

pub(super) extern "C" fn hr_libcall_ceil_f32(x: f32) -> f32 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f32(bits);
    }
    let t = hr_libcall_trunc_f32(x);
    if x > t {
        let r = t + 1.0;
        if r == 0.0 && (bits & (1u32 << 31)) != 0 {
            -0.0
        } else {
            r
        }
    } else {
        t
    }
}

pub(super) extern "C" fn hr_libcall_nearest_f64(x: f64) -> f64 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f64(bits);
    }
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let sign = bits & (1u64 << 63);
    let abs_bits = bits & !(1u64 << 63);
    let exp = ((abs_bits >> 52) & 0x7ff) as i32 - 1023;
    if exp >= 52 {
        return x;
    }
    let ax = f64::from_bits(abs_bits);
    let at = hr_libcall_trunc_f64(ax);
    let diff = ax - at;
    let ar = if diff > 0.5 {
        at + 1.0
    } else if diff < 0.5 {
        at
    } else if ((at as u64) & 1) != 0 {
        at + 1.0
    } else {
        at
    };
    f64::from_bits(ar.to_bits() | sign)
}

pub(super) extern "C" fn hr_libcall_nearest_f32(x: f32) -> f32 {
    let bits = x.to_bits();
    if x.is_nan() {
        return canonical_nan_f32(bits);
    }
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let sign = bits & (1u32 << 31);
    let abs_bits = bits & !(1u32 << 31);
    let exp = ((abs_bits >> 23) & 0xff) as i32 - 127;
    if exp >= 23 {
        return x;
    }
    let ax = f32::from_bits(abs_bits);
    let at = hr_libcall_trunc_f32(ax);
    let diff = ax - at;
    let ar = if diff > 0.5 {
        at + 1.0
    } else if diff < 0.5 {
        at
    } else if ((at as u32) & 1) != 0 {
        at + 1.0
    } else {
        at
    };
    f32::from_bits(ar.to_bits() | sign)
}

fn resolve_libcall_addr(lc: LibCall) -> Result<u64, &'static str> {
    match lc {
        LibCall::CeilF32 => Ok(hr_libcall_ceil_f32 as *const () as usize as u64),
        LibCall::CeilF64 => Ok(hr_libcall_ceil_f64 as *const () as usize as u64),
        LibCall::FloorF32 => Ok(hr_libcall_floor_f32 as *const () as usize as u64),
        LibCall::FloorF64 => Ok(hr_libcall_floor_f64 as *const () as usize as u64),
        LibCall::TruncF32 => Ok(hr_libcall_trunc_f32 as *const () as usize as u64),
        LibCall::TruncF64 => Ok(hr_libcall_trunc_f64 as *const () as usize as u64),
        LibCall::NearestF32 => Ok(hr_libcall_nearest_f32 as *const () as usize as u64),
        LibCall::NearestF64 => Ok(hr_libcall_nearest_f64 as *const () as usize as u64),
        _ => Err("unhandled cranelift LibCall relocation"),
    }
}

/// ARM64 `BL <imm26>` base opcode (`0b100101 << 26`).
const ARM64_BL_OPCODE: u32 = 0x9400_0000;
/// Bitmask for ARM64 `B`/`BL` 26-bit signed instruction-word immediate.
const ARM64_CALL_IMM26_MASK: u32 = 0x03FF_FFFF;
/// Minimum signed 26-bit instruction-word displacement (`-33_554_432` words = `-128 MiB`).
const ARM64_CALL_MIN_WORDS: i128 = -(1i128 << 25);
/// Maximum signed 26-bit instruction-word displacement (`+33_554_431` words = `+128 MiB - 4`).
const ARM64_CALL_MAX_WORDS: i128 = (1i128 << 25) - 1;

/// Encode a 26-bit signed word-offset ARM64 `BL`/`B` branch immediate into `slot`.
pub(super) fn encode_arm64_call_reloc(
    slot: &mut [u8; 4],
    pc: u64,
    target_addr: u64,
    addend: i64,
) -> Result<(), &'static str> {
    let delta = (target_addr as i128) + (addend as i128) - (pc as i128);
    if (delta & 0b11) != 0 {
        return Err("relocation Arm64Call target is not 4-byte aligned");
    }
    let word_offset = delta >> 2;
    if !(ARM64_CALL_MIN_WORDS..=ARM64_CALL_MAX_WORDS).contains(&word_offset) {
        return Err("relocation Arm64Call displacement out of 26-bit range");
    }
    let imm26 = (word_offset as i32 as u32) & ARM64_CALL_IMM26_MASK;
    let existing = u32::from_le_bytes(*slot);
    let opcode = match existing & !ARM64_CALL_IMM26_MASK {
        0 => ARM64_BL_OPCODE,
        preserved => preserved,
    };
    *slot = (opcode | imm26).to_le_bytes();
    Ok(())
}

pub(super) fn patch_relocations(
    code: &mut [u8],
    relocs: &[FinalizedMachReloc],
    func_base_addr: u64,
) -> Result<(), &'static str> {
    for reloc in relocs {
        let target_addr = match &reloc.target {
            FinalizedRelocTarget::ExternalName(ExternalName::LibCall(lc)) => {
                resolve_libcall_addr(*lc)?
            }
            FinalizedRelocTarget::Func(off) => func_base_addr
                .checked_add(*off as u64)
                .ok_or("function relocation target overflow")?,
            _ => return Err("unhandled cranelift relocation target"),
        };
        let off = reloc.offset as usize;
        match reloc.kind {
            Reloc::Abs8 => {
                let end = off.checked_add(8).ok_or("relocation offset overflow")?;
                let slot = code
                    .get_mut(off..end)
                    .ok_or("relocation Abs8 out of code buffer bounds")?;
                let val = (target_addr as i64).wrapping_add(reloc.addend) as u64;
                slot.copy_from_slice(&val.to_le_bytes());
            }
            Reloc::X86CallPCRel4 | Reloc::X86PCRel4 => {
                let end = off.checked_add(4).ok_or("relocation offset overflow")?;
                let slot = code
                    .get_mut(off..end)
                    .ok_or("relocation PCRel4 out of code buffer bounds")?;
                let pc = func_base_addr
                    .checked_add(reloc.offset as u64)
                    .ok_or("relocation PC overflow")?;
                let delta = (target_addr as i128) + (reloc.addend as i128) - (pc as i128);
                let rel32 = i32::try_from(delta).map_err(|err| {
                    super::log_compile_err("relocation PCRel4 displacement out of i32 range", err)
                })?;
                slot.copy_from_slice(&rel32.to_le_bytes());
            }
            Reloc::Arm64Call => {
                let end = off.checked_add(4).ok_or("relocation offset overflow")?;
                let slot_slice = code
                    .get_mut(off..end)
                    .ok_or("relocation Arm64Call out of code buffer bounds")?;
                let pc = func_base_addr
                    .checked_add(reloc.offset as u64)
                    .ok_or("relocation PC overflow")?;
                let mut inst = [slot_slice[0], slot_slice[1], slot_slice[2], slot_slice[3]];
                encode_arm64_call_reloc(&mut inst, pc, target_addr, reloc.addend)?;
                slot_slice.copy_from_slice(&inst);
            }
            _ => return Err("unhandled cranelift relocation kind"),
        }
    }
    Ok(())
}
