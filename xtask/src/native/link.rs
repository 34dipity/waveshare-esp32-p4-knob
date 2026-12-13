use std::collections::BTreeSet;
const RUNTIME: &[&str] = &[
    "bad_alloc.cc",
    "class_type_info.cc",
    "ctype_.c",
    "del_op.cc",
    "del_ops.cc",
    "del_opv.cc",
    "dtoa.c",
    "eh_catch.cc",
    "eh_exception.cc",
    "eh_globals.cc",
    "eh_term_handler.cc",
    "eh_terminate.cc",
    "environ.c",
    "envlock.c",
    "errno.c",
    "fclose.c",
    "fflush.c",
    "fileno.c",
    "findfp.c",
    "flags.c",
    "fopen.c",
    "fputc.c",
    "fseek.c",
    "fseeko.c",
    "fvwrite.c",
    "fwalk.c",
    "fwrite.c",
    "gdtoa-gethex.c",
    "gdtoa-hexnan.c",
    "getenv.c",
    "getenv_r.c",
    "impure.c",
    "iswspace.c",
    "iswspace_l.c",
    "locale.c",
    "localeconv.c",
    "mbrtowc.c",
    "mbtowc_r.c",
    "mprec.c",
    "new_handler.cc",
    "new_op.cc",
    "new_opv.cc",
    "new_opvnt.cc",
    "printf.c",
    "putc.c",
    "puts.c",
    "reent.c",
    "refill.c",
    "s_frexp.c",
    "s_nan.c",
    "sccl.c",
    "sf_nan.c",
    "si_class_type_info.cc",
    "snprintf.c",
    "sprint_r.c",
    "sprintf.c",
    "sscanf.c",
    "ssprint_r.c",
    "ssputs_r.c",
    "stdio.c",
    "strchrnul.c",
    "strerror.c",
    "strtod.c",
    "strtol.c",
    "strtoll.c",
    "strtoul.c",
    "strtoull.c",
    "svfiprintf.c",
    "svfiscanf.c",
    "svfprintf.c",
    "svfscanf.c",
    "sysclose.c",
    "sysfcntl.c",
    "sysgettod.c",
    "syslseek.c",
    "sysopen.c",
    "sysread.c",
    "sysstat.c",
    "syswrite.c",
    "tinfo.cc",
    "u_strerr.c",
    "ungetc.c",
    "vfiprintf.c",
    "vfprintf.c",
    "vprintf.c",
    "vsnprintf.c",
    "wctomb_r.c",
    "xpg_strerror_r.c",
];

const WIRELESS: &[&str] = &[
    "ieee80211.o",
    "ieee80211_action.o",
    "ieee80211_api.o",
    "ieee80211_coex.o",
    "ieee80211_crypto_sms4.o",
    "ieee80211_hostap.o",
    "ieee80211_ht.o",
    "ieee80211_input.o",
    "ieee80211_ioctl.o",
    "ieee80211_nvs.o",
    "ieee80211_output.o",
    "ieee80211_pp_ops.o",
    "ieee80211_scan.o",
    "ieee80211_sta.o",
    "ieee80211_supplicant.o",
    "ieee80211_timer.o",
    "ieee80211_wifi.o",
    "wl_chm.o",
    "wl_cnx.o",
];

fn rust(name: &str) -> bool {
    if name.len() == 25
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        return true;
    }
    let Some((unit, index)) = name.rsplit_once("-cgu.") else {
        return false;
    };
    let Some((package, hash)) = unit.rsplit_once('.') else {
        return false;
    };
    !package.is_empty()
        && package
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !hash.is_empty()
        && hash.bytes().all(|b| b.is_ascii_hexdigit())
        && !index.is_empty()
        && index.bytes().all(|b| b.is_ascii_digit())
}

pub fn check<'a>(
    compiled: &BTreeSet<String>,
    names: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let mut matched = false;
    let mut unknown = BTreeSet::new();
    for name in names {
        let source = name.strip_suffix(".obj").unwrap_or(name);
        if compiled.contains(source) {
            matched = true;
        } else if !rust(name) && !RUNTIME.contains(&name) && !WIRELESS.contains(&name) {
            unknown.insert(name);
        }
    }
    if !unknown.is_empty() {
        return Err(format!("unregistered linked files: {unknown:?}"));
    }
    if !matched {
        return Err("no compiler input appears in the linked file table".into());
    }
    Ok(())
}

pub fn files<'a>(symbols: impl Iterator<Item = (object::SymbolKind, &'a str)>) -> Vec<&'a str> {
    use object::SymbolKind::{File, Unknown};
    let mut files = Vec::new();
    let mut symbols = symbols.peekable();
    while let Some((kind, name)) = symbols.next() {
        if kind == File && !(name.is_empty() && symbols.peek() == Some(&(Unknown, "_rtc_code_end")))
        {
            files.push(name);
        }
    }
    files
}
