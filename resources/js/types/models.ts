// Port tu Angular `interfaces/model.ts` (file-manager-fe), khop shape JSON
// cua API LaraNAS (§5 ke-hoach). Bo PrimeNG TreeNode; id la number
// (backend tra so) nhung van chap nhan string o mot so cho cu.

export interface Permissions {
    create: boolean;
    read: boolean;
    update: boolean;
    delete: boolean;
}

export interface User {
    username: string;
    name: string;
    id: number;
    /** Chi co trong `admin/list-user`. */
    role?: GlobalRole;
    app_list_folders?: Folder[];
}

export interface Members {
    admin: User[];
    editors: User[];
    viewers: User[];
}

export interface Folder {
    created_at: string;
    folder_id: number | null;
    id: number;
    name: string;
    updated_at: string;
    deleted_at?: string | null;
    /** Days left before the trash purge (trash listing only). */
    days_remaining?: number;
    parent?: Folder | null;
    /** "Giới hạn truy cập": không nhận quyền từ thư mục cha. */
    is_restricted?: boolean;
    permission: Permissions | string;
    permissions?: Permissions;
    app_list_user: Members;
    role?: string; // api my-folder
    breadcrumb?: string; // api my-folder
    _display?: boolean;
    childrens?: Folder[]; // api admin/folder/home
    type?: string; // main-list
}

export interface FileItem {
    created_at: string;
    folder_id: number;
    id: number;
    name: string;
    path: string;
    size: number;
    permissions?: Permissions;
    /** Kich thuoc da format (`convertBytes(size)`), tinh o client. */
    _size: string;
    type: string;
    updated_at: string;
    upload_by: string;
    /** Uploader id (owner column shows "tôi" for the signed-in user). */
    user_id?: number;
    deleted_at?: string | null;
    /** Days left before the trash purge (trash listing only). */
    days_remaining?: number;
    _display?: boolean;
}

export type Item = FileItem | Folder;

export function isFile(item: Item): item is FileItem {
    return 'size' in item;
}

export type GlobalRole = 'member' | 'manager' | 'admin';

export interface SharedProps {
    name: string;
    /** `permissions`: tên các quyền hệ thống của người đang đăng nhập (admin có đủ). */
    auth: { user: User | null; role: GlobalRole; permissions?: string[] };
    status?: string | null;
    csp_nonce?: string | null;
    [key: string]: unknown;
}

export type DiskDriver = 'local' | 's3' | 'sftp' | 'webdav' | 'ftp';
export type DiskHealthStatus = 'online' | 'degraded' | 'offline';
export type DiskUsageLevel = 'ok' | 'yellow' | 'red';

export interface DiskUsageInfo {
    total: number | null;
    free: number | null;
    used: number;
    files_count: number;
}

export interface DiskConfigPublic {
    mount_path?: string;
    bucket?: string;
    region?: string;
    endpoint?: string | null;
    path_style?: boolean;
    public_url?: string | null;
    access_key?: string | null;
    has_secret?: boolean;
    credentials_from_env?: boolean;
}

export interface StorageDisk {
    id: number;
    name: string;
    driver: DiskDriver;
    is_default: boolean;
    is_enabled: boolean;
    read_only: boolean;
    health: { status: DiskHealthStatus; message: string | null; checked_at: string | null };
    config?: DiskConfigPublic | null;
    usage?: DiskUsageInfo;
}

export interface DiskRescanReport {
    orphan_db: { id: number; path: string }[];
    orphan_disk: string[];
}

export interface DiskMigration {
    id: number;
    source_disk_id: number;
    target_disk_id: number;
    status: string;
    total_files: number;
    moved_files: number;
    failed_files: number;
    bytes_moved: number;
    started_at: string | null;
    finished_at: string | null;
    created_at: string | null;
}

export interface DiskIndex {
    id: number;
    disk_id: number;
    /** Directory on the disk; empty = the whole disk. */
    path: string;
    folder: { id: number; name: string } | null;
    user: { id: number; name: string; username: string } | null;
    reassign: boolean;
    status: string;
    total_files: number;
    indexed_files: number;
    known_files: number;
    reassigned_files: number;
    failed_files: number;
    error: string | null;
    started_at: string | null;
    finished_at: string | null;
    created_at: string | null;
}

export interface PlacementRule {
    id: number;
    folder_id: number | null;
    shared_drive_id: number | null;
    disk_id: number;
}
