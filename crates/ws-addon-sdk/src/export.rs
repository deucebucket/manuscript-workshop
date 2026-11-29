//! The `export_addon!` macro and the wasm-side runtime it uses.

/// Export an [`Addon`](crate::Addon) type (needs `Default`) as the WASM
/// entry points of ABI v0. Expands to nothing on non-wasm targets.
#[cfg(target_arch = "wasm32")]
#[macro_export]
macro_rules! export_addon {
    ($t:ty) => {
        static __WS_INSTANCE: ::std::sync::Mutex<Option<$t>> = ::std::sync::Mutex::new(None);

        #[unsafe(no_mangle)]
        pub extern "C" fn ws_abi() -> u32 {
            $crate::API_VERSION
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ws_alloc(len: u32) -> u32 {
            $crate::rt::alloc(len)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ws_free(ptr: u32, len: u32) {
            $crate::rt::free(ptr, len)
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn ws_handle(ptr: u32, len: u32) -> u64 {
            $crate::rt::handle(&__WS_INSTANCE, ptr, len)
        }
    };
}

#[cfg(not(target_arch = "wasm32"))]
#[macro_export]
macro_rules! export_addon {
    ($t:ty) => {};
}

#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub mod rt {
    use crate::{Addon, Event, Host, HostReply, HostRequest, Reply};
    use serde_json::Value;
    use std::sync::Mutex;

    #[link(wasm_import_module = "ws")]
    extern "C" {
        #[link_name = "call"]
        fn host_call(ptr: u32, len: u32) -> u64;
    }

    pub fn alloc(len: u32) -> u32 {
        Box::into_raw(vec![0u8; len as usize].into_boxed_slice()) as *mut u8 as u32
    }

    pub fn free(ptr: u32, len: u32) {
        // SAFETY: the host only frees (ptr, len) pairs that came from `alloc`/`leak`.
        unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr as *mut u8, len as usize))) }
    }

    /// Leak `bytes` into guest memory, packed `(ptr << 32) | len`.
    fn leak(bytes: Vec<u8>) -> u64 {
        let len = bytes.len() as u64;
        let ptr = Box::into_raw(bytes.into_boxed_slice()) as *mut u8 as u64;
        (ptr << 32) | len
    }

    fn take(packed: u64) -> Vec<u8> {
        let (ptr, len) = ((packed >> 32) as u32, packed as u32);
        // SAFETY: the host wrote `len` bytes at `ptr` in memory from `ws_alloc`.
        let v = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) }.to_vec();
        free(ptr, len);
        v
    }

    struct WasmHost;

    impl Host for WasmHost {
        fn call(&mut self, func: &str, args: Value) -> Result<Value, String> {
            let req = serde_json::to_vec(&HostRequest { func: func.into(), args }).map_err(|e| e.to_string())?;
            let len = req.len() as u32;
            let packed = leak(req);
            // SAFETY: the request buffer stays alive until freed below.
            let out = unsafe { host_call((packed >> 32) as u32, len) };
            free((packed >> 32) as u32, len);
            let reply: HostReply = serde_json::from_slice(&take(out)).map_err(|e| e.to_string())?;
            reply.into()
        }
    }

    pub fn handle<A: Addon + Default>(slot: &Mutex<Option<A>>, ptr: u32, len: u32) -> u64 {
        // SAFETY: the host wrote the event JSON at (ptr, len); it frees that buffer itself.
        let input = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
        let reply = match serde_json::from_slice::<Event>(input) {
            Ok(ev) => {
                let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
                guard.get_or_insert_with(A::default).handle(ev, &mut WasmHost)
            }
            Err(e) => Reply { log: vec![format!("bad event: {e}")], ..Reply::default() },
        };
        leak(serde_json::to_vec(&reply).unwrap_or_else(|_| b"{}".to_vec()))
    }
}

/// Native builds have no wasm runtime; the module exists so the path resolves.
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod rt {}
