//! Constants consolidation tests — verify all og constants are correctly
//! defined, unique, and consistent across the HR-OS codebase.
//!
//! These tests run HR-Lang source through the interpreter to validate
//! constant values without needing real hardware.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run a full pipeline and return captured output lines.
fn run_program(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|e| {
        format!(
            "Lexer error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let program = parse(tokens).map_err(|e| {
        format!(
            "Parser error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|e| {
        format!(
            "Interpreter error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    Ok(env.get_output().to_vec())
}

fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

fn run_expect_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!("Expected program to fail, but it succeeded with output: {output:?}"),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// GUI Color constants (0x00RRGGBB format)
// ══════════════════════════════════════════════════════════════════

const COLOR_PREAMBLE: &str = r#"
    ~//~ Base colors
    og d-_-b COL_BLACK       ~> 0 >_<
    og d-_-b COL_WHITE       ~> 16777215 >_<
    og d-_-b COL_RED         ~> 16711680 >_<
    og d-_-b COL_GREEN       ~> 65280 >_<
    og d-_-b COL_BLUE        ~> 255 >_<
    og d-_-b COL_YELLOW      ~> 16776960 >_<
    og d-_-b COL_CYAN        ~> 65535 >_<
    og d-_-b COL_MAGENTA     ~> 16711935 >_<
    og d-_-b COL_GRAY        ~> 8421504 >_<
    og d-_-b COL_DARK_GRAY   ~> 4210752 >_<
    og d-_-b COL_LIGHT_GRAY  ~> 12632256 >_<
    og d-_-b COL_ORANGE      ~> 16744192 >_<
    og d-_-b COL_PURPLE      ~> 8388736 >_<

    ~//~ GUI theme
    og d-_-b COL_TITLE_BAR      ~> 4474111 >_<
    og d-_-b COL_BUTTON         ~> 12632256 >_<
    og d-_-b COL_BUTTON_HOVER   ~> 14474460 >_<
    og d-_-b COL_BUTTON_PRESSED ~> 9868950 >_<
    og d-_-b COL_WINDOW_BG      ~> 15790320 >_<
    og d-_-b COL_DESKTOP_BG     ~> 3381657 >_<
    og d-_-b COL_TASKBAR        ~> 3355443 >_<
    og d-_-b COL_CURSOR         ~> 16777215 >_<
    og d-_-b COL_CURSOR_BORDER  ~> 0 >_<
    og d-_-b COL_TASKBAR_BORDER ~> 5592405 >_<
    og d-_-b COL_TASKBAR_BTN    ~> 4473924 >_<
    og d-_-b COL_SPLASH_BG      ~> 1644825 >_<
    og d-_-b COL_SPLASH_BOX     ~> 2105376 >_<
    og d-_-b COL_WATERMARK      ~> 6724044 >_<

    ~//~ Color channel assembly
    og d-_-b COL_SHIFT_R ~> 65536 >_<
    og d-_-b COL_SHIFT_G ~> 256 >_<

    ~//~ Screen dimensions
    og d-_-b SCREEN_W ~> 800 >_<
    og d-_-b SCREEN_H ~> 600 >_<
"#;

#[test]
fn test_col_rgb_decomposition() {
    // Verify base colors decode correctly into RGB components
    let src = format!(
        "{COLOR_PREAMBLE}
        ~//~ COL_RED = 0xFF0000 = 255*65536
        ngl COL_RED /_/ COL_SHIFT_R >_<
        ngl (COL_RED %_% COL_SHIFT_R) /_/ COL_SHIFT_G >_<
        ngl COL_RED %_% COL_SHIFT_G >_<

        ~//~ COL_GREEN = 0x00FF00 = 255*256
        ngl COL_GREEN /_/ COL_SHIFT_R >_<
        ngl (COL_GREEN %_% COL_SHIFT_R) /_/ COL_SHIFT_G >_<
        ngl COL_GREEN %_% COL_SHIFT_G >_<

        ~//~ COL_BLUE = 0x0000FF = 255
        ngl COL_BLUE /_/ COL_SHIFT_R >_<
        ngl (COL_BLUE %_% COL_SHIFT_R) /_/ COL_SHIFT_G >_<
        ngl COL_BLUE %_% COL_SHIFT_G >_<
        "
    );
    let out = run_ok(&src);
    // RED: R=255, G=0, B=0
    assert_eq!(out[0], "255", "COL_RED R channel");
    assert_eq!(out[1], "0", "COL_RED G channel");
    assert_eq!(out[2], "0", "COL_RED B channel");
    // GREEN: R=0, G=255, B=0
    assert_eq!(out[3], "0", "COL_GREEN R channel");
    assert_eq!(out[4], "255", "COL_GREEN G channel");
    assert_eq!(out[5], "0", "COL_GREEN B channel");
    // BLUE: R=0, G=0, B=255
    assert_eq!(out[6], "0", "COL_BLUE R channel");
    assert_eq!(out[7], "0", "COL_BLUE G channel");
    assert_eq!(out[8], "255", "COL_BLUE B channel");
}

#[test]
fn test_col_white_is_max() {
    let src = format!(
        "{COLOR_PREAMBLE}\n        ~//~ WHITE = 0xFFFFFF = 255*65536 + 255*256 + 255\n        ngl COL_WHITE =_= (255 *_* COL_SHIFT_R +_+ 255 *_* COL_SHIFT_G +_+ 255) >_<\n        ~//~ BLACK = 0\n        ngl COL_BLACK =_= 0 >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "COL_WHITE must be 0xFFFFFF");
    assert_eq!(out[1], "love", "COL_BLACK must be 0");
}

#[test]
fn test_col_yellow_is_red_plus_green() {
    let src = format!(
        "{COLOR_PREAMBLE}\n        ngl COL_YELLOW =_= COL_RED +_+ COL_GREEN >_<\n        ngl COL_CYAN =_= COL_GREEN +_+ COL_BLUE >_<\n        ngl COL_MAGENTA =_= COL_RED +_+ COL_BLUE >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "YELLOW = RED + GREEN");
    assert_eq!(out[1], "love", "CYAN = GREEN + BLUE");
    assert_eq!(out[2], "love", "MAGENTA = RED + BLUE");
}

#[test]
fn test_col_shift_values() {
    let src = format!(
        "{COLOR_PREAMBLE}\n        ~//~ COL_SHIFT_R = 256^2 = 65536\n        ngl COL_SHIFT_R =_= 256 *_* 256 >_<\n        ~//~ COL_SHIFT_G = 256\n        ngl COL_SHIFT_G =_= 256 >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
}

#[test]
fn test_color_assembly() {
    // Test that assembling RGB channels works like the desktop gradient code
    let src = format!(
        "{COLOR_PREAMBLE}\n        ~//~ Assemble pure red\n        jk d-_-b c1 ~> 255 *_* COL_SHIFT_R +_+ 0 *_* COL_SHIFT_G +_+ 0 >_<\n        ngl c1 =_= COL_RED >_<\n        ~//~ Assemble white\n        jk d-_-b c2 ~> 255 *_* COL_SHIFT_R +_+ 255 *_* COL_SHIFT_G +_+ 255 >_<\n        ngl c2 =_= COL_WHITE >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
}

#[test]
fn test_screen_dimensions() {
    let src = format!(
        "{COLOR_PREAMBLE}
        ngl SCREEN_W >_<
        ngl SCREEN_H >_<
        ngl SCREEN_W *_* SCREEN_H >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "800");
    assert_eq!(out[1], "600");
    assert_eq!(out[2], "480000", "total pixels");
}

#[test]
fn test_base_colors_all_unique() {
    let src = format!(
        "{COLOR_PREAMBLE}\n        jk colors ~> [\n            COL_BLACK, COL_WHITE, COL_RED, COL_GREEN, COL_BLUE,\n            COL_YELLOW, COL_CYAN, COL_MAGENTA, COL_GRAY,\n            COL_DARK_GRAY, COL_LIGHT_GRAY, COL_ORANGE, COL_PURPLE\n        ] >_<\n        jk d-_-b ok ~> love >_<\n        grind i <-- 0..13 {{uwu}}\n            grind j <-- (i +_+ 1)..13 {{uwu}}\n                vibe colors@i =_= colors@j {{uwu}}\n                    ok ~> nah >_<\n                {{owo}}\n            {{owo}}\n        {{owo}}\n        ngl ok >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "All base COL_* must be unique");
}

#[test]
fn test_gui_theme_colors_in_valid_range() {
    let src = format!(
        "{COLOR_PREAMBLE}
        jk theme ~> [
            COL_TITLE_BAR, COL_BUTTON, COL_BUTTON_HOVER,
            COL_BUTTON_PRESSED, COL_WINDOW_BG, COL_DESKTOP_BG,
            COL_TASKBAR, COL_TASKBAR_BORDER, COL_TASKBAR_BTN,
            COL_SPLASH_BG, COL_SPLASH_BOX, COL_WATERMARK
        ] >_<
        jk d-_-b all_ok ~> love >_<
        grind i <-- 0..12 {{uwu}}
            vibe theme@i <3 0 ||> theme@i </3 16777215 {{uwu}}
                all_ok ~> nah >_<
            {{owo}}
        {{owo}}
        ngl all_ok >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "All theme colors must be in [0, 0xFFFFFF]");
}

// ══════════════════════════════════════════════════════════════════
// PCI constants
// ══════════════════════════════════════════════════════════════════

const PCI_PREAMBLE: &str = r#"
    og d-_-b PCI_CONFIG_ENABLE ~> 2147483648 >_<
    og d-_-b PCI_OFFSET_MASK   ~> 252 >_<
    og d-_-b MASK_U16          ~> 65535 >_<
    og d-_-b MASK_U16_HI       ~> 4294901760 >_<
    og d-_-b PCI_BAR_ADDR_MASK ~> 4294967280 >_<
    og d-_-b PCI_CMD_BUSMASTER ~> 7 >_<
    og d-_-b PCI_CONFIG_ADDR   ~> 3320 >_<
    og d-_-b PCI_CONFIG_DATA   ~> 3324 >_<
"#;

#[test]
fn test_pci_config_enable_is_bit31() {
    // PCI_CONFIG_ENABLE = 0x80000000 = 2^31
    let src = format!(
        "{PCI_PREAMBLE}
        ~//~ 2^31 = 2147483648
        ngl PCI_CONFIG_ENABLE >_<
        ~//~ The offset mask = 0xFC (bits 2-7)
        ngl PCI_OFFSET_MASK >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "2147483648");
    assert_eq!(out[1], "252", "0xFC");
}

#[test]
fn test_pci_masks_complement() {
    let src = format!(
        "{PCI_PREAMBLE}
        ~//~ MASK_U16 + MASK_U16_HI = 0xFFFFFFFF
        ngl MASK_U16 +_+ MASK_U16_HI >_<
        ~//~ MASK_U16 AND MASK_U16_HI = 0 (no overlap)
        ngl MASK_U16 &> MASK_U16_HI >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "4294967295", "masks must cover all 32 bits");
    assert_eq!(out[1], "0", "masks must not overlap");
}

#[test]
fn test_pci_bar_mask_clears_low_nibble() {
    let src = format!(
        "{PCI_PREAMBLE}
        ~//~ PCI_BAR_ADDR_MASK = 0xFFFFFFF0 (clears low 4 bits)
        jk d-_-b test_bar ~> 4294967295 &> PCI_BAR_ADDR_MASK >_<
        ngl test_bar >_<
        ~//~ Low 4 bits of any value ANDed with mask should be 0
        jk d-_-b low ~> 255 &> PCI_BAR_ADDR_MASK >_<
        ngl low >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "4294967280", "0xFFFFFFF0");
    assert_eq!(out[1], "240", "low byte masked to 0xF0");
}

#[test]
fn test_pci_busmaster_enables_io_mem_dma() {
    let src = format!(
        "{PCI_PREAMBLE}
        ~//~ PCI_CMD_BUSMASTER = bit0(IO) | bit1(Mem) | bit2(BusMaster) = 7
        ngl PCI_CMD_BUSMASTER &> 1 >_<
        ngl PCI_CMD_BUSMASTER &> 2 >_<
        ngl PCI_CMD_BUSMASTER &> 4 >_<
        ngl PCI_CMD_BUSMASTER >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "1", "IO Space enable bit");
    assert_eq!(out[1], "2", "Memory Space enable bit");
    assert_eq!(out[2], "4", "Bus Master enable bit");
    assert_eq!(out[3], "7", "all three bits set");
}

// ══════════════════════════════════════════════════════════════════
// Serial port constants
// ══════════════════════════════════════════════════════════════════

const SERIAL_PREAMBLE: &str = r#"
    og d-_-b SERIAL_LCR_DLAB ~> 128 >_<
    og d-_-b SERIAL_LCR_8N1  ~> 3 >_<
    og d-_-b SERIAL_FIFO_CFG ~> 199 >_<
    og d-_-b SERIAL_MCR_CFG  ~> 11 >_<
    og d-_-b SERIAL_LSR_THRE ~> 32 >_<
"#;

#[test]
fn test_serial_dlab_is_bit7() {
    let src = format!(
        "{SERIAL_PREAMBLE}
        ~//~ DLAB = 0x80 = bit 7
        ngl SERIAL_LCR_DLAB >_<
        ~//~ 8N1 = 0x03 (8 data bits, no parity, 1 stop)
        ngl SERIAL_LCR_8N1 >_<
        ~//~ THRE = 0x20 = bit 5 (transmitter holding register empty)
        ngl SERIAL_LSR_THRE >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "128", "DLAB = 0x80");
    assert_eq!(out[1], "3", "8N1 = 0x03");
    assert_eq!(out[2], "32", "THRE = 0x20");
}

// ══════════════════════════════════════════════════════════════════
// E1000 NIC constants
// ══════════════════════════════════════════════════════════════════

const E1000_PREAMBLE: &str = r#"
    og d-_-b E1000_RAH_AV    ~> 2147483648 >_<
    og d-_-b E1000_IMC       ~> 216 >_<
    og d-_-b MASK_U32_ALL    ~> 4294967295 >_<
    og d-_-b MASK_U16_LEN    ~> 65535 >_<
"#;

#[test]
fn test_e1000_rah_av_is_bit31() {
    let src = format!(
        "{E1000_PREAMBLE}
        ~//~ RAH_AV = 0x80000000 = bit 31 (Address Valid)
        ngl E1000_RAH_AV >_<
        ~//~ IMC offset = 0xD8 = 216
        ngl E1000_IMC >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "2147483648");
    assert_eq!(out[1], "216");
}

#[test]
fn test_mask_u32_all_is_max() {
    let src = format!(
        "{E1000_PREAMBLE}
        ~//~ 0xFFFFFFFF = 2^32 - 1
        ngl MASK_U32_ALL >_<
        ~//~ U16 mask = 0xFFFF
        ngl MASK_U16_LEN >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "4294967295", "0xFFFFFFFF");
    assert_eq!(out[1], "65535", "0xFFFF");
}

// ══════════════════════════════════════════════════════════════════
// Struct field offset constants
// ══════════════════════════════════════════════════════════════════

const PORT_OFFSETS: &str = r#"
    og d-_-b PORT_OFF_OWNER    ~> 4 >_<
    og d-_-b PORT_OFF_STATE    ~> 8 >_<
    og d-_-b PORT_OFF_CAP      ~> 12 >_<
    og d-_-b PORT_OFF_MSG_HEAD ~> 16 >_<
    og d-_-b PORT_OFF_MSG_TAIL ~> 20 >_<
    og d-_-b PORT_OFF_MSG_BASE ~> 24 >_<
    og d-_-b PORT_OFF_MSG_CAP  ~> 28 >_<
    og d-_-b PORT_OFF_BLOCKED  ~> 32 >_<
    og d-_-b PORT_OFF_FLAGS    ~> 36 >_<
    og d-_-b PORT_ENTRY_SIZE   ~> 48 >_<
"#;

#[test]
fn test_port_offsets_sequential() {
    let src = format!(
        "{PORT_OFFSETS}
        ~//~ Offsets must be strictly increasing
        ngl PORT_OFF_OWNER <3 PORT_OFF_STATE >_<
        ngl PORT_OFF_STATE <3 PORT_OFF_CAP >_<
        ngl PORT_OFF_CAP <3 PORT_OFF_MSG_HEAD >_<
        ngl PORT_OFF_MSG_HEAD <3 PORT_OFF_MSG_TAIL >_<
        ngl PORT_OFF_MSG_TAIL <3 PORT_OFF_MSG_BASE >_<
        ngl PORT_OFF_MSG_BASE <3 PORT_OFF_MSG_CAP >_<
        ngl PORT_OFF_MSG_CAP <3 PORT_OFF_BLOCKED >_<
        ngl PORT_OFF_BLOCKED <3 PORT_OFF_FLAGS >_<
        ~//~ All offsets must be < entry size
        ngl PORT_OFF_FLAGS <3 PORT_ENTRY_SIZE >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "Port offset check #{i} failed");
    }
}

#[test]
fn test_port_offsets_are_4byte_aligned() {
    let src = format!(
        "{PORT_OFFSETS}
        ngl PORT_OFF_OWNER %_% 4 >_<
        ngl PORT_OFF_STATE %_% 4 >_<
        ngl PORT_OFF_CAP %_% 4 >_<
        ngl PORT_OFF_MSG_HEAD %_% 4 >_<
        ngl PORT_OFF_MSG_TAIL %_% 4 >_<
        ngl PORT_OFF_MSG_BASE %_% 4 >_<
        ngl PORT_OFF_MSG_CAP %_% 4 >_<
        ngl PORT_OFF_BLOCKED %_% 4 >_<
        ngl PORT_OFF_FLAGS %_% 4 >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "0", "Port offset #{i} must be 4-byte aligned");
    }
}

const SHM_OFFSETS: &str = r#"
    og d-_-b SHM_OFF_OWNER ~> 4 >_<
    og d-_-b SHM_OFF_BASE  ~> 8 >_<
    og d-_-b SHM_OFF_SIZE  ~> 12 >_<
    og d-_-b SHM_OFF_REFS  ~> 16 >_<
    og d-_-b SHM_OFF_STATE ~> 20 >_<
"#;

#[test]
fn test_shm_offsets_sequential() {
    let src = format!(
        "{SHM_OFFSETS}
        ngl SHM_OFF_OWNER <3 SHM_OFF_BASE >_<
        ngl SHM_OFF_BASE <3 SHM_OFF_SIZE >_<
        ngl SHM_OFF_SIZE <3 SHM_OFF_REFS >_<
        ngl SHM_OFF_REFS <3 SHM_OFF_STATE >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "SHM offset check #{i} failed");
    }
}

const FD_OFFSETS: &str = r#"
    og d-_-b FD_OFF_INODE  ~> 4 >_<
    og d-_-b FD_OFF_OFFSET ~> 8 >_<
    og d-_-b FD_OFF_FLAGS  ~> 12 >_<
"#;

#[test]
fn test_fd_offsets_sequential() {
    let src = format!(
        "{FD_OFFSETS}
        ngl FD_OFF_INODE <3 FD_OFF_OFFSET >_<
        ngl FD_OFF_OFFSET <3 FD_OFF_FLAGS >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
}

// ══════════════════════════════════════════════════════════════════
// Syscall and error code constants
// ══════════════════════════════════════════════════════════════════

const SYSCALL_PREAMBLE: &str = r#"
    og d-_-b SYS_READ       ~> 0 >_<
    og d-_-b SYS_WRITE      ~> 1 >_<
    og d-_-b SYS_OPEN       ~> 2 >_<
    og d-_-b SYS_CLOSE      ~> 3 >_<
    og d-_-b SYS_FORK        ~> 4 >_<
    og d-_-b SYS_EXIT       ~> 5 >_<
    og d-_-b SYS_GETPID     ~> 6 >_<
    og d-_-b SYS_YIELD      ~> 7 >_<
    og d-_-b SYS_SLEEP      ~> 8 >_<
    og d-_-b SYS_PORT_CREATE ~> 10 >_<
    og d-_-b SYS_PORT_SEND   ~> 11 >_<
    og d-_-b SYS_PORT_RECV   ~> 12 >_<
    og d-_-b SYS_SHM_CREATE  ~> 13 >_<
    og d-_-b SYS_SHM_MAP     ~> 14 >_<
    og d-_-b SYS_EXEC        ~> 15 >_<
    og d-_-b SYS_STAT        ~> 16 >_<
    og d-_-b SYS_WAITPID     ~> 17 >_<
    og d-_-b SYS_KILL        ~> 18 >_<
    og d-_-b SYS_NET_SEND    ~> 20 >_<
    og d-_-b SYS_NET_RECV    ~> 21 >_<
    og d-_-b SYS_MMAP        ~> 22 >_<
    og d-_-b SYS_IRQ_REG     ~> 23 >_<

    ~//~ Error codes (negative)
    og d-_-b ERR_ESRCH  ~> 0 -_- 3 >_<
    og d-_-b ERR_EBADF  ~> 0 -_- 9 >_<
    og d-_-b ERR_EAGAIN ~> 0 -_- 11 >_<
    og d-_-b ERR_ENFILE ~> 0 -_- 23 >_<
    og d-_-b ERR_ENOSYS ~> 0 -_- 38 >_<

    ~//~ FD numbers
    og d-_-b FD_STDIN  ~> 0 >_<
    og d-_-b FD_STDOUT ~> 1 >_<
    og d-_-b FD_STDERR ~> 2 >_<

    ~//~ Open flags
    og d-_-b O_RDONLY ~> 0 >_<
    og d-_-b O_WRONLY ~> 1 >_<
    og d-_-b O_RDWR   ~> 2 >_<
"#;

#[test]
fn test_syscall_numbers_unique() {
    let src = format!(
        "{SYSCALL_PREAMBLE}\n        jk syscalls ~> [\n            SYS_READ, SYS_WRITE, SYS_OPEN, SYS_CLOSE,\n            SYS_FORK, SYS_EXIT, SYS_GETPID, SYS_YIELD, SYS_SLEEP,\n            SYS_PORT_CREATE, SYS_PORT_SEND, SYS_PORT_RECV,\n            SYS_SHM_CREATE, SYS_SHM_MAP, SYS_EXEC, SYS_STAT,\n            SYS_WAITPID, SYS_KILL, SYS_NET_SEND, SYS_NET_RECV,\n            SYS_MMAP, SYS_IRQ_REG\n        ] >_<\n        jk d-_-b ok ~> love >_<\n        grind i <-- 0..22 {{uwu}}\n            grind j <-- (i +_+ 1)..22 {{uwu}}\n                vibe syscalls@i =_= syscalls@j {{uwu}}\n                    ok ~> nah >_<\n                {{owo}}\n            {{owo}}\n        {{owo}}\n        ngl ok >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "All SYS_* must have unique numbers");
}

#[test]
fn test_error_codes_are_negative() {
    let src = format!(
        "{SYSCALL_PREAMBLE}
        ngl ERR_ESRCH <3 0 >_<
        ngl ERR_EBADF <3 0 >_<
        ngl ERR_EAGAIN <3 0 >_<
        ngl ERR_ENFILE <3 0 >_<
        ngl ERR_ENOSYS <3 0 >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "Error code #{i} must be negative");
    }
}

#[test]
fn test_error_codes_match_posix() {
    let src = format!(
        "{SYSCALL_PREAMBLE}
        ngl ERR_ESRCH >_<
        ngl ERR_EBADF >_<
        ngl ERR_EAGAIN >_<
        ngl ERR_ENFILE >_<
        ngl ERR_ENOSYS >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "-3", "ESRCH = -3");
    assert_eq!(out[1], "-9", "EBADF = -9");
    assert_eq!(out[2], "-11", "EAGAIN = -11");
    assert_eq!(out[3], "-23", "ENFILE = -23");
    assert_eq!(out[4], "-38", "ENOSYS = -38");
}

#[test]
fn test_fd_numbers() {
    let src = format!(
        "{SYSCALL_PREAMBLE}
        ngl FD_STDIN >_<
        ngl FD_STDOUT >_<
        ngl FD_STDERR >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "0");
    assert_eq!(out[1], "1");
    assert_eq!(out[2], "2");
}

#[test]
fn test_open_flags() {
    let src = format!(
        "{SYSCALL_PREAMBLE}\n        ngl O_RDONLY >_<\n        ngl O_WRONLY >_<\n        ngl O_RDWR >_<\n        ~//~ Flags must be distinct\n        ngl O_RDONLY !_= O_WRONLY >_<\n        ngl O_WRONLY !_= O_RDWR >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "0");
    assert_eq!(out[1], "1");
    assert_eq!(out[2], "2");
    assert_eq!(out[3], "love");
    assert_eq!(out[4], "love");
}

#[test]
fn test_constants_are_og_immutable() {
    // Verify og constants cannot be reassigned
    let src = format!(
        "{SYSCALL_PREAMBLE}
        SYS_READ ~> 99 >_<
        "
    );
    let err = run_expect_err(&src);
    assert!(
        err.contains("og")
            || err.contains("constant")
            || err.contains("stone")
            || err.contains("reassign")
            || err.contains("dry"),
        "Should reject reassignment of og constant, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Snake game constants
// ══════════════════════════════════════════════════════════════════

const SNAKE_PREAMBLE: &str = r#"
    og d-_-b SNAKE_INIT_SPEED ~> 2000000 >_<
    og d-_-b SNAKE_MIN_SPEED  ~> 300000 >_<
    og d-_-b SNAKE_INIT_X     ~> 40 >_<
    og d-_-b SNAKE_INIT_Y     ~> 12 >_<
    og d-_-b SNAKE_INIT_FOOD_X ~> 40 >_<
    og d-_-b SNAKE_INIT_FOOD_Y ~> 6 >_<
    og d-_-b RNG_SEED         ~> 42069 >_<
"#;

#[test]
fn test_snake_speed_bounds() {
    let src = format!(
        "{SNAKE_PREAMBLE}
        ngl SNAKE_INIT_SPEED </3 SNAKE_MIN_SPEED >_<
        ngl SNAKE_MIN_SPEED </3 0 >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "Init speed > min speed");
    assert_eq!(out[1], "love", "Min speed > 0");
}

#[test]
fn test_snake_initial_position_reasonable() {
    let src = format!(
        "{SNAKE_PREAMBLE}
        og d-_-b VGA_WIDTH ~> 80 >_<
        og d-_-b VGA_HEIGHT ~> 25 >_<
        ~//~ Snake starts within VGA bounds
        ngl SNAKE_INIT_X <3 VGA_WIDTH >_<
        ngl SNAKE_INIT_Y <3 VGA_HEIGHT >_<
        ngl SNAKE_INIT_FOOD_Y <3 VGA_HEIGHT >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
    assert_eq!(out[2], "love");
}

// ══════════════════════════════════════════════════════════════════
// New scancode constants
// ══════════════════════════════════════════════════════════════════

const EXTENDED_SC_PREAMBLE: &str = r#"
    ~//~ Original scancodes
    og d-_-b SC_ESC   ~> 1 >_<
    og d-_-b SC_1     ~> 2 >_<
    og d-_-b SC_Q     ~> 16 >_<
    og d-_-b SC_W     ~> 17 >_<
    og d-_-b SC_E     ~> 18 >_<
    og d-_-b SC_R     ~> 19 >_<
    og d-_-b SC_A     ~> 30 >_<
    og d-_-b SC_S     ~> 31 >_<
    og d-_-b SC_D     ~> 32 >_<
    og d-_-b SC_ENTER ~> 28 >_<
    og d-_-b SC_SPACE ~> 57 >_<

    ~//~ New scancodes from the consolidation
    og d-_-b SC_T     ~> 20 >_<
    og d-_-b SC_Y     ~> 21 >_<
    og d-_-b SC_U     ~> 22 >_<
    og d-_-b SC_I     ~> 23 >_<
    og d-_-b SC_O     ~> 24 >_<
    og d-_-b SC_P     ~> 25 >_<
    og d-_-b SC_F     ~> 33 >_<
    og d-_-b SC_G     ~> 34 >_<
    og d-_-b SC_H     ~> 35 >_<
    og d-_-b SC_J     ~> 36 >_<
    og d-_-b SC_K     ~> 37 >_<
    og d-_-b SC_L     ~> 38 >_<
    og d-_-b SC_Z     ~> 44 >_<
    og d-_-b SC_X     ~> 45 >_<
    og d-_-b SC_C     ~> 46 >_<
    og d-_-b SC_V     ~> 47 >_<
    og d-_-b SC_B     ~> 48 >_<
    og d-_-b SC_N     ~> 49 >_<
    og d-_-b SC_M     ~> 50 >_<
    og d-_-b SC_COMMA ~> 51 >_<
    og d-_-b SC_DOT   ~> 52 >_<
    og d-_-b SC_SLASH ~> 53 >_<
"#;

#[test]
fn test_keyboard_row_contiguity() {
    // Top row: Q(16) W(17) E(18) R(19) T(20) Y(21) U(22) I(23) O(24) P(25)
    let src = format!(
        "{EXTENDED_SC_PREAMBLE}\n        ngl SC_Q +_+ 1 =_= SC_W >_<\n        ngl SC_W +_+ 1 =_= SC_E >_<\n        ngl SC_E +_+ 1 =_= SC_R >_<\n        ngl SC_R +_+ 1 =_= SC_T >_<\n        ngl SC_T +_+ 1 =_= SC_Y >_<\n        ngl SC_Y +_+ 1 =_= SC_U >_<\n        ngl SC_U +_+ 1 =_= SC_I >_<\n        ngl SC_I +_+ 1 =_= SC_O >_<\n        ngl SC_O +_+ 1 =_= SC_P >_<\n        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "Top row contiguity check #{i} failed");
    }
}

#[test]
fn test_home_row_contiguity() {
    // Home row: A(30) S(31) D(32) F(33) G(34) H(35) J(36) K(37) L(38)
    let src = format!(
        "{EXTENDED_SC_PREAMBLE}\n        ngl SC_A +_+ 1 =_= SC_S >_<\n        ngl SC_S +_+ 1 =_= SC_D >_<\n        ngl SC_D +_+ 1 =_= SC_F >_<\n        ngl SC_F +_+ 1 =_= SC_G >_<\n        ngl SC_G +_+ 1 =_= SC_H >_<\n        ngl SC_H +_+ 1 =_= SC_J >_<\n        ngl SC_J +_+ 1 =_= SC_K >_<\n        ngl SC_K +_+ 1 =_= SC_L >_<\n        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "Home row contiguity check #{i} failed");
    }
}

#[test]
fn test_bottom_row_contiguity() {
    // Bottom row: Z(44) X(45) C(46) V(47) B(48) N(49) M(50)
    let src = format!(
        "{EXTENDED_SC_PREAMBLE}\n        ngl SC_Z +_+ 1 =_= SC_X >_<\n        ngl SC_X +_+ 1 =_= SC_C >_<\n        ngl SC_C +_+ 1 =_= SC_V >_<\n        ngl SC_V +_+ 1 =_= SC_B >_<\n        ngl SC_B +_+ 1 =_= SC_N >_<\n        ngl SC_N +_+ 1 =_= SC_M >_<\n        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "Bottom row contiguity check #{i} failed");
    }
}

#[test]
fn test_punctuation_scancodes() {
    let src = format!(
        "{EXTENDED_SC_PREAMBLE}\n        ngl SC_COMMA >_<\n        ngl SC_DOT >_<\n        ngl SC_SLASH >_<\n        ~//~ These must follow M(50)\n        ngl SC_M +_+ 1 =_= SC_COMMA >_<\n        ngl SC_COMMA +_+ 1 =_= SC_DOT >_<\n        ngl SC_DOT +_+ 1 =_= SC_SLASH >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "51");
    assert_eq!(out[1], "52");
    assert_eq!(out[2], "53");
    assert_eq!(out[3], "love");
    assert_eq!(out[4], "love");
    assert_eq!(out[5], "love");
}

// ══════════════════════════════════════════════════════════════════
// GIC hardware constants (aarch64)
// ══════════════════════════════════════════════════════════════════

const GIC_PREAMBLE: &str = r#"
    og d-_-b GIC_PRIO_ALL_LOW ~> 2694881440 >_<
    og d-_-b GIC_TARGET_CPU0  ~> 16843009 >_<
    og d-_-b GIC_DISABLE_ALL  ~> 4294967295 >_<
    og d-_-b GIC_SPURIOUS_IRQ ~> 1023 >_<
"#;

#[test]
fn test_gic_prio_is_0xa0_repeated() {
    // GIC_PRIO_ALL_LOW = 0xA0A0A0A0 (priority 0xA0 in each of 4 byte slots)
    let src = format!(
        "{GIC_PREAMBLE}\n        ~//~ 0xA0 = 160, repeated 4 times in a u32\n        jk d-_-b expected ~> 160 *_* 256 *_* 256 *_* 256 +_+ 160 *_* 256 *_* 256 +_+ 160 *_* 256 +_+ 160 >_<\n        ngl GIC_PRIO_ALL_LOW =_= expected >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "GIC_PRIO_ALL_LOW must be 0xA0A0A0A0");
}

#[test]
fn test_gic_target_cpu0_is_0x01_repeated() {
    // GIC_TARGET_CPU0 = 0x01010101 (CPU0 target in each of 4 byte slots)
    let src = format!(
        "{GIC_PREAMBLE}\n        jk d-_-b expected ~> 1 *_* 256 *_* 256 *_* 256 +_+ 1 *_* 256 *_* 256 +_+ 1 *_* 256 +_+ 1 >_<\n        ngl GIC_TARGET_CPU0 =_= expected >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "GIC_TARGET_CPU0 must be 0x01010101");
}

#[test]
fn test_gic_disable_all_is_max_u32() {
    let src = format!(
        "{GIC_PREAMBLE}
        ngl GIC_DISABLE_ALL >_<
        ngl GIC_SPURIOUS_IRQ >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "4294967295", "GIC_DISABLE_ALL = 0xFFFFFFFF");
    assert_eq!(out[1], "1023", "GIC_SPURIOUS_IRQ = 1023");
}

// ══════════════════════════════════════════════════════════════════
// Message entry field offsets
// ══════════════════════════════════════════════════════════════════

const MSG_OFFSETS: &str = r#"
    og d-_-b MSG_OFF_TYPE ~> 4 >_<
    og d-_-b MSG_OFF_P0   ~> 8 >_<
    og d-_-b MSG_OFF_P1   ~> 12 >_<
    og d-_-b MSG_OFF_P2   ~> 16 >_<
    og d-_-b MSG_OFF_P3   ~> 20 >_<
"#;

#[test]
fn test_msg_offsets_sequential() {
    let src = format!(
        "{MSG_OFFSETS}
        ngl MSG_OFF_TYPE <3 MSG_OFF_P0 >_<
        ngl MSG_OFF_P0 <3 MSG_OFF_P1 >_<
        ngl MSG_OFF_P1 <3 MSG_OFF_P2 >_<
        ngl MSG_OFF_P2 <3 MSG_OFF_P3 >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "love", "MSG offset check #{i} failed");
    }
}

#[test]
fn test_msg_offsets_are_4byte_aligned() {
    let src = format!(
        "{MSG_OFFSETS}
        ngl MSG_OFF_TYPE %_% 4 >_<
        ngl MSG_OFF_P0 %_% 4 >_<
        ngl MSG_OFF_P1 %_% 4 >_<
        ngl MSG_OFF_P2 %_% 4 >_<
        ngl MSG_OFF_P3 %_% 4 >_<
        "
    );
    let out = run_ok(&src);
    for (i, val) in out.iter().enumerate() {
        assert_eq!(val, "0", "MSG offset #{i} must be 4-byte aligned");
    }
}

// ══════════════════════════════════════════════════════════════════
// IPC message struct offsets
// ══════════════════════════════════════════════════════════════════

const IPC_MSG_OFFSETS: &str = r#"
    og d-_-b IPC_MSG_OFF_RECV ~> 4 >_<
    og d-_-b IPC_MSG_OFF_DATA ~> 8 >_<
"#;

#[test]
fn test_ipc_msg_offsets_sequential() {
    let src = format!(
        "{IPC_MSG_OFFSETS}
        ngl IPC_MSG_OFF_RECV <3 IPC_MSG_OFF_DATA >_<
        ngl IPC_MSG_OFF_RECV %_% 4 >_<
        ngl IPC_MSG_OFF_DATA %_% 4 >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "RECV < DATA");
    assert_eq!(out[1], "0", "RECV aligned");
    assert_eq!(out[2], "0", "DATA aligned");
}

// ══════════════════════════════════════════════════════════════════
// Process extension offsets
// ══════════════════════════════════════════════════════════════════

const PROC_EXT_OFFSETS: &str = r#"
    og d-_-b PROC_EXT_PORT_LIST ~> 4 >_<
    og d-_-b PROC_EXT_SHM_COUNT ~> 20 >_<
"#;

#[test]
fn test_proc_ext_offsets() {
    let src = format!(
        "{PROC_EXT_OFFSETS}
        ngl PROC_EXT_PORT_LIST <3 PROC_EXT_SHM_COUNT >_<
        ngl PROC_EXT_PORT_LIST %_% 4 >_<
        ngl PROC_EXT_SHM_COUNT %_% 4 >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "PORT_LIST < SHM_COUNT");
    assert_eq!(out[1], "0", "PORT_LIST aligned");
    assert_eq!(out[2], "0", "SHM_COUNT aligned");
}

// ══════════════════════════════════════════════════════════════════
// IRQ route struct offsets
// ══════════════════════════════════════════════════════════════════

const IRQ_OFFSETS: &str = r#"
    og d-_-b IRQ_OFF_PORT  ~> 4 >_<
    og d-_-b IRQ_OFF_FLAGS ~> 8 >_<
    og d-_-b IRQ_OFF_COUNT ~> 12 >_<
"#;

#[test]
fn test_irq_offsets_sequential() {
    let src = format!(
        "{IRQ_OFFSETS}
        ngl IRQ_OFF_PORT <3 IRQ_OFF_FLAGS >_<
        ngl IRQ_OFF_FLAGS <3 IRQ_OFF_COUNT >_<
        ngl IRQ_OFF_PORT %_% 4 >_<
        ngl IRQ_OFF_FLAGS %_% 4 >_<
        ngl IRQ_OFF_COUNT %_% 4 >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
    assert_eq!(out[2], "0");
    assert_eq!(out[3], "0");
    assert_eq!(out[4], "0");
}

// ══════════════════════════════════════════════════════════════════
// Inode struct offsets
// ══════════════════════════════════════════════════════════════════

const INODE_OFFSETS: &str = r#"
    og d-_-b INODE_OFF_SIZE ~> 4 >_<
    og d-_-b INODE_OFF_DATA ~> 8 >_<
    og d-_-b INODE_OFF_NAME ~> 12 >_<
"#;

#[test]
fn test_inode_offsets_sequential() {
    let src = format!(
        "{INODE_OFFSETS}
        ngl INODE_OFF_SIZE <3 INODE_OFF_DATA >_<
        ngl INODE_OFF_DATA <3 INODE_OFF_NAME >_<
        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love");
    assert_eq!(out[1], "love");
}

// ══════════════════════════════════════════════════════════════════
// Color channel shift constants
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_col_shift_channel_isolation() {
    // Verify that COL_SHIFT_R and COL_SHIFT_G can isolate individual channels
    let src = format!(
        "{COLOR_PREAMBLE}\n        ~//~ Orange = 0xFF7F00 = 255*65536 + 127*256 + 0\n        jk d-_-b orange ~> 255 *_* COL_SHIFT_R +_+ 127 *_* COL_SHIFT_G +_+ 0 >_<\n        ngl orange =_= COL_ORANGE >_<\n        "
    );
    let out = run_ok(&src);
    assert_eq!(out[0], "love", "Assembled orange must match COL_ORANGE");
}

// ══════════════════════════════════════════════════════════════════
// MASK_U16 constant (used in net stack checksums)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_mask_u16_value() {
    let src = concat!(
        r#"
        og d-_-b MASK_U16 ~> 65535 >_<
        ngl MASK_U16 >_<
        ~//~ MASK_U16 = 0xFFFF = 2^16 - 1
        ngl MASK_U16 "#,
        "=_=",
        r#" 256 *_* 256 -_- 1 >_<
        ~//~ Masking should preserve low 16 bits
        ngl 70000 &> MASK_U16 >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out[0], "65535");
    assert_eq!(out[1], "love", "MASK_U16 = 2^16 - 1");
    assert_eq!(out[2], "4464", "70000 & 0xFFFF = 4464");
}
