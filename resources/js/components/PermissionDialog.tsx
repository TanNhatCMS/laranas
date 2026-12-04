import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../lib/api';
import type { Folder } from '../types/models';

type Role = 'admin' | 'editor' | 'viewer';
interface Member {
    id: number;
    name: string;
}
interface MembersData {
    admin: Member[];
    editors: Member[];
    viewers: Member[];
}
interface UserOption {
    id: number;
    name: string;
    username: string;
}

interface PermissionDialogProps {
    folder: Folder;
    currentUserId?: number;
    /** System administrator: always allowed to manage members. */
    isSystemAdmin?: boolean;
    onBack: () => void;
    onChanged?: () => void;
}

const ROLES: Role[] = ['admin', 'editor', 'viewer'];

/** Controls are shown only to folder admins (or the system admin). */
export function canManageMembers(members: MembersData | null, userId: number | undefined, isSystemAdmin: boolean) {
    if (isSystemAdmin) return true;
    return !!members && userId !== undefined && members.admin.some((m) => m.id === userId);
}

export default function PermissionDialog({
    folder,
    currentUserId,
    isSystemAdmin = false,
    onBack,
    onChanged,
}: PermissionDialogProps) {
    const [members, setMembers] = useState<MembersData | null>(null);
    const [users, setUsers] = useState<UserOption[]>([]);
    const [addUserId, setAddUserId] = useState('');
    const [addRole, setAddRole] = useState<Role>('viewer');
    const [error, setError] = useState('');

    const canManage = canManageMembers(members, currentUserId, isSystemAdmin);

    const load = useCallback(async () => {
        try {
            const res = await apiPost<MembersData>('/api/v1/admin/folder/list-user', { folder_id: folder.id });
            if (res.success && res.data) setMembers(res.data);
            else setError(res.message ?? 'Không tải được danh sách thành viên.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
        }
    }, [folder.id]);

    useEffect(() => {
        void load();
    }, [load]);

    useEffect(() => {
        if (!canManage) return;
        apiPost<{ users: UserOption[] }>('/api/v1/admin/list-user', { get_all: true })
            .then((res) => {
                const list = res.data?.users ?? [];
                setUsers(list);
                if (list.length > 0) setAddUserId((cur) => cur || String(list[0].id));
            })
            .catch(() => undefined);
    }, [canManage]);

    async function mutate(path: string, userId: number, role: Role) {
        setError('');
        try {
            const res = await apiPost(path, { authorization: [{ user_id: userId, role, folder_id: folder.id }] });
            if (!res.success) {
                setError(res.message ?? 'Thao tác không thành công.');
                return false;
            }
            onChanged?.();
            await load();
            return true;
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Đã có lỗi xảy ra.');
            return false;
        }
    }

    async function changeRole(userId: number, from: Role, to: Role) {
        if (from === to) return;
        // add-user keeps only the highest role, so remove the old one first and add the new one.
        if (await mutate('/api/v1/admin/folder/remove-user', userId, from)) {
            await mutate('/api/v1/admin/folder/add-user', userId, to);
        }
    }

    async function remove(userId: number, role: Role) {
        if (!window.confirm('Gỡ người dùng này khỏi thư mục?')) return;
        await mutate('/api/v1/admin/folder/remove-user', userId, role);
    }

    function add(event: React.FormEvent) {
        event.preventDefault();
        if (addUserId) void mutate('/api/v1/admin/folder/add-user', Number(addUserId), addRole);
    }

    const groups: [Role, Member[]][] = members
        ? [
              ['admin', members.admin],
              ['editor', members.editors],
              ['viewer', members.viewers],
          ]
        : [];

    return (
        <section aria-label="Quyền thư mục">
            <h1 className="mb-3 text-lg font-semibold">Quyền thư mục: {folder.name}</h1>
            {error && <p className="mb-2 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
            <div className="mb-4 space-y-3">
                {groups.map(([role, list]) => (
                    <div key={role}>
                        <h3 className="text-sm font-semibold capitalize">{role}</h3>
                        {list.length === 0 ? (
                            <p className="text-xs text-gray-400">Không có.</p>
                        ) : (
                            <ul className="divide-y">
                                {list.map((u) => (
                                    <li key={u.id} className="flex items-center justify-between py-1 text-sm">
                                        <span>{u.name}</span>
                                        {canManage && (
                                            <span className="flex items-center gap-2">
                                                <select
                                                    aria-label={`Đổi quyền ${u.name}`}
                                                    value={role}
                                                    onChange={(e) =>
                                                        void changeRole(u.id, role, e.target.value as Role)
                                                    }
                                                    className="rounded border border-gray-300 px-1 py-0.5 text-xs"
                                                >
                                                    {ROLES.map((r) => (
                                                        <option key={r} value={r}>
                                                            {r}
                                                        </option>
                                                    ))}
                                                </select>
                                                <button
                                                    type="button"
                                                    className="text-xs text-red-600"
                                                    onClick={() => void remove(u.id, role)}
                                                >
                                                    Gỡ
                                                </button>
                                            </span>
                                        )}
                                    </li>
                                ))}
                            </ul>
                        )}
                    </div>
                ))}
            </div>
            <div className="flex flex-wrap gap-2">
                {canManage && (
                    <form onSubmit={add} className="flex flex-wrap gap-2">
                        <select
                            aria-label="Người dùng"
                            value={addUserId}
                            onChange={(e) => setAddUserId(e.target.value)}
                            className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                        >
                            {users.map((u) => (
                                <option key={u.id} value={u.id}>
                                    {u.name} ({u.username})
                                </option>
                            ))}
                        </select>
                        <select
                            aria-label="Vai trò"
                            value={addRole}
                            onChange={(e) => setAddRole(e.target.value as Role)}
                            className="rounded-md border border-gray-300 px-2 py-1.5 text-sm"
                        >
                            {ROLES.map((r) => (
                                <option key={r} value={r}>
                                    {r}
                                </option>
                            ))}
                        </select>
                        <button
                            type="submit"
                            className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                        >
                            Thêm vào thư mục
                        </button>
                    </form>
                )}
                <button type="button" onClick={onBack} className="rounded-md bg-gray-200 px-3 py-1.5 text-sm">
                    Quay lại
                </button>
            </div>
        </section>
    );
}
