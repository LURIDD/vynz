//! Vynz ortak çekirdeği. Arayüzden bağımsız parçalar burada durur; masaüstü (Slint)
//! doğrudan, Android (Kotlin) `android/ffi` üzerinden UniFFI ile kullanır.

pub mod innertube;
pub mod listens;
pub mod listfind;
pub mod lyrics;
pub mod model;
pub mod net;
pub mod quick;
pub mod recommend;
pub mod song;
pub mod source;
pub mod stream_cache;
pub mod sync;
pub mod ytfast;
