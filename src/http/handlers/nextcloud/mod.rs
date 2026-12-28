//! Lớp API tương thích Nextcloud (docs/spec-nextcloud-compat.md). Handler đặt tên theo
//! method của giao thức (`propfind`, `mkcol`…) thay vì theo động từ CRUD: đây là lớp bám
//! đúng hợp đồng của một giao thức có sẵn, không phải tài nguyên REST của LaraNAS.
pub mod account;
pub mod activity;
pub mod dav;
pub mod login_flow;
pub mod ocs;
pub mod previews;
pub mod search;
pub mod shares;
pub mod status;
