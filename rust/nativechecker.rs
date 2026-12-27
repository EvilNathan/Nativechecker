//! nativechecker core — Fase 8.
//!
//! Plugin asli nativechecker (by Wyu; README mirror
//! Konstantinos-Sk/Nativechecker, clean-room dari README): saat
//! script load, mencetak native mana yang dinyatakan script tapi
//! tidak disediakan server/plugin mana pun — penyebab error
//! "File or function is not found" yang tidak pernah menyebut
//! nama fungsinya. Harus ditaruh terakhir di baris `plugins`
//! server.cfg agar semua plugin lain sudah mendaftarkan native.
//! **Tidak ada `.inc`, tidak ada native.**
//!
//! Di server ini validasinya core dan selalu aktif (tidak perlu
//! baris plugins): sesudah semua binding selesai di
//! `scripts::load_amx` (native bawaan/stub → plugin Rust dinamis →
//! dispatch `AmxLoad` plugin legacy), native tabel script yang
//! belum ter-bind dicatat ke log dengan format asli:
//! `Error: Function not registered: '<nama>'`.
//!
//! Catatan jujur:
//! - Native bawaan yang masih stub (return 0) ter-bind, jadi tidak
//!   dilaporkan missing — tapi dihitung terpisah sebagai stub agar
//!   tidak dikira implementasi penuh.
//! - Bila hook SYSREQ plugin (`amx_SetCallback`) terpasang, native
//!   tak ter-bind masih bisa ditangani hook; laporan menandai itu.

use crate::amx::Amx;

/// Hasil validasi native satu script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCheckReport {
    /// Nama script (path/nama file) untuk konteks log.
    pub script: String,
    /// Total entri tabel natives script.
    pub total: usize,
    /// Native unik yang tidak ter-bind implementasi apa pun.
    pub missing: Vec<String>,
    /// Native unik yang ter-bind stub bawaan (belum implementasi).
    pub stubs: Vec<String>,
    /// Hook SYSREQ plugin terpasang (missing mungkin tertangani).
    pub sysreq_hook: bool,
}

impl NativeCheckReport {
    pub fn is_clean(&self) -> bool {
        self.missing.is_empty()
    }

    /// Baris log format nativechecker asli + ringkasan core.
    pub fn log_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .missing
            .iter()
            .map(|name| format!("Error: Function not registered: '{name}'"))
            .collect();
        if !self.missing.is_empty() {
            lines.push(format!(
                "nativechecker: {} native tidak terdaftar di '{}' ({} total){}",
                self.missing.len(),
                self.script,
                self.total,
                if self.sysreq_hook {
                    " — hook SYSREQ plugin terpasang, mungkin ditangani di runtime"
                } else {
                    ""
                }
            ));
        }
        lines
    }
}

/// Validasi native satu AMX yang sudah selesai di-bind.
pub fn check(script: &str, amx: &Amx) -> NativeCheckReport {
    let names = amx.native_names();
    let mut missing: Vec<String> = Vec::new();
    for name in amx.unbound_native_names() {
        if !missing.contains(&name) {
            missing.push(name);
        }
    }
    let mut stubs: Vec<String> = Vec::new();
    for name in &names {
        if !missing.contains(name) && crate::natives::is_stub(name) && !stubs.contains(name) {
            stubs.push(name.clone());
        }
    }
    NativeCheckReport {
        script: script.to_string(),
        total: names.len(),
        missing,
        stubs,
        sysreq_hook: amx.has_sysreq_hook(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amx::{Amx, Cell};

    /// AMX minimal non-compact (layout sama builder diagnostics):
    /// header 56, publics, natives, nametable, code [HALT,0].
    fn build_amx(natives: &[&str]) -> Vec<u8> {
        let code: [Cell; 2] = [120, 0];
        let publics_off = 56usize;
        let natives_off = publics_off;
        let libs = natives_off + 8 * natives.len();
        let mut names = Vec::new();
        let mut nameofs = Vec::new();
        let maxlen = natives.iter().map(|s| s.len()).max().unwrap_or(0);
        let mut off = libs + 2;
        for name in natives {
            nameofs.push(off);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
            off += name.len() + 1;
        }
        let cod = off;
        let dat = cod + code.len() * 4;
        let hea = dat;
        let stp = dat + 4096;
        let mut b = Vec::new();
        let mut put_i32 = |b: &mut Vec<u8>, v: i32| b.extend_from_slice(&v.to_le_bytes());
        let mut put_u16 = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_le_bytes());
        put_i32(&mut b, hea as i32);
        put_u16(&mut b, 0xF1E0); // AMX_MAGIC
        b.push(8);
        b.push(8);
        put_u16(&mut b, 0);
        put_u16(&mut b, 8);
        put_i32(&mut b, cod as i32);
        put_i32(&mut b, dat as i32);
        put_i32(&mut b, hea as i32);
        put_i32(&mut b, stp as i32);
        put_i32(&mut b, 8);
        put_i32(&mut b, publics_off as i32);
        put_i32(&mut b, natives_off as i32);
        put_i32(&mut b, libs as i32);
        put_i32(&mut b, libs as i32);
        put_i32(&mut b, libs as i32);
        put_i32(&mut b, libs as i32);
        assert_eq!(b.len(), 56);
        for i in 0..natives.len() {
            put_i32(&mut b, 0);
            put_i32(&mut b, nameofs[i] as i32);
        }
        put_u16(&mut b, maxlen as u16);
        b.extend_from_slice(&names);
        for &c in &code {
            put_i32(&mut b, c);
        }
        b
    }

    #[test]
    fn missing_reported_bound_and_stub_not() {
        // print = native nyata, Streamer_Update = tidak ada yang
        // mendaftarkan di test ini, duplikat dihitung sekali.
        let mut amx = Amx::load_from_bytes(build_amx(&[
            "print",
            "Streamer_Update",
            "Streamer_Update",
            "Missing_Two",
        ]))
        .expect("load");
        crate::natives::register_all(&mut amx);
        let report = check("gamemodes/test.amx", &amx);
        assert_eq!(report.total, 4);
        assert_eq!(report.missing, vec!["Streamer_Update", "Missing_Two"]);
        assert!(!report.is_clean());
        let lines = report.log_lines();
        assert_eq!(lines[0], "Error: Function not registered: 'Streamer_Update'");
        assert_eq!(lines[1], "Error: Function not registered: 'Missing_Two'");
        assert!(lines[2].contains("2 native tidak terdaftar"));
    }

    #[test]
    fn clean_when_all_bound() {
        let mut amx = Amx::load_from_bytes(build_amx(&["print", "printf"])).expect("load");
        crate::natives::register_all(&mut amx);
        let report = check("gm.amx", &amx);
        assert!(report.is_clean());
        assert!(report.log_lines().is_empty());
    }
}
