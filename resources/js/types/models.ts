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
    deleted_at?: string | null;
    /** Days left before the trash purge (trash listing only). */
    days_remaining?: number;
    _display?: boolean;
}

export type Item = FileItem | Folder;

export function isFile(item: Item): item is FileItem {
    return 'size' in item;
}

export interface SharedProps {
    name: string;
    auth: { user: User | null };
    status?: string | null;
    [key: string]: unknown;
}
