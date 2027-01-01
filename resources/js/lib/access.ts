import { usePage } from '@inertiajs/react';
import type { SharedProps } from '../types/models';

/** Quyền hệ thống của người đang đăng nhập, để ẩn thao tác không dùng được. Máy chủ vẫn tự kiểm tra. */
export function useAccess(): { isAdmin: boolean; can: (permission: string) => boolean } {
    const { role, permissions = [] } = usePage<SharedProps>().props.auth;
    const isAdmin = role === 'admin';
    return { isAdmin, can: (permission) => isAdmin || permissions.includes(permission) };
}
