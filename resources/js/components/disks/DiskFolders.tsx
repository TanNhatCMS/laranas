import { Alert, Button, Card, Empty, Input, List, Select, Space, Typography } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';
import type { StorageDisk, User } from '../../types/models';

export type FolderRole = 'admin' | 'editor' | 'viewer';

interface DiskFolder {
    id: number;
    name: string;
    disk_id: number;
    rule_id: number;
    members: { admin: User[]; editors: User[]; viewers: User[] };
}

export const ROLE_LABEL: Record<FolderRole, string> = {
    admin: 'Quản trị',
    editor: 'Chỉnh sửa',
    viewer: 'Chỉ xem',
};

export function pageItems(value: unknown): User[] {
    if (Array.isArray(value)) return value as User[];
    if (value && typeof value === 'object' && Array.isArray((value as { data?: unknown }).data)) {
        return (value as { data: User[] }).data;
    }
    return [];
}

function membersOf(folder: DiskFolder): { user: User; role: FolderRole }[] {
    return [
        ...folder.members.admin.map((user) => ({ user, role: 'admin' as const })),
        ...folder.members.editors.map((user) => ({ user, role: 'editor' as const })),
        ...folder.members.viewers.map((user) => ({ user, role: 'viewer' as const })),
    ];
}

/** Thu muc goc tren mot o dia (tep trong do luu len o nay) va nguoi dung duoc gan vao. */
export default function DiskFolders({ disk }: { disk: StorageDisk }) {
    const [folders, setFolders] = useState<DiskFolder[]>([]);
    const [users, setUsers] = useState<User[]>([]);
    const [name, setName] = useState('');
    const [picks, setPicks] = useState<Record<number, { userId: string; role: FolderRole }>>({});
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');

    const load = useCallback(async () => {
        try {
            const res = await apiPost<{ folders: DiskFolder[] }>('/api/v1/admin/disks/folders', { disk_id: disk.id });
            if (res.success) setFolders(res.data?.folders ?? []);
            else setError(res.message ?? 'Không tải được thư mục của ổ đĩa.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được thư mục của ổ đĩa.');
        }
    }, [disk.id]);

    useEffect(() => {
        void load();
        void (async () => {
            try {
                const res = await apiPost<{ users: unknown }>('/api/v1/admin/list-user', { get_all: true });
                setUsers(pageItems(res.data?.users));
            } catch {
                setUsers([]);
            }
        })();
    }, [load]);

    async function call(path: string, body: Record<string, unknown>, ok: string): Promise<boolean> {
        setError('');
        setMessage('');
        try {
            const res = await apiPost(path, body);
            if (res.success) {
                setMessage(res.message ?? ok);
                await load();
                return true;
            }
            setError(res.message ?? 'Thao tác thất bại.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Thao tác thất bại.');
        }
        return false;
    }

    async function createFolder(event: React.FormEvent) {
        event.preventDefault();
        if (!name.trim()) return;
        const done = await call(
            '/api/v1/admin/disks/folders/create',
            { disk_id: disk.id, name: name.trim() },
            'Đã tạo thư mục trên ổ đĩa.',
        );
        if (done) setName('');
    }

    function setMember(folderId: number, userId: number, role: FolderRole | null) {
        void call(
            '/api/v1/admin/disks/folders/members',
            { disk_id: disk.id, folder_id: folderId, user_id: userId, role },
            role ? 'Đã gán người dùng vào thư mục.' : 'Đã gỡ người dùng khỏi thư mục.',
        );
    }

    return (
        <section aria-label={`Thư mục trên ổ ${disk.name}`} className="disk-subpanel">
            <Card size="small" title="Thư mục trên ổ đĩa">
                <Space direction="vertical" size="middle" style={{ width: '100%' }}>
                    {message && <Alert type="success" showIcon title={message} />}
                    {error && <Alert type="error" showIcon title={error} />}
                    <form onSubmit={createFolder} className="disk-folder-create">
                        <Input
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            placeholder="Tên thư mục mới"
                            aria-label="Tên thư mục mới"
                        />
                        <Button type="primary" htmlType="submit" disabled={!name.trim()}>
                            Tạo thư mục
                        </Button>
                    </form>
                    {folders.length === 0 ? (
                        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Chưa có thư mục nào trên ổ này." />
                    ) : (
                        <List
                            dataSource={folders}
                            split={false}
                            renderItem={(folder) => {
                                const pick = picks[folder.id] ?? { userId: '', role: 'editor' as FolderRole };
                                return (
                                    <List.Item className="disk-folder-item">
                                        <Card size="small" title={folder.name} style={{ width: '100%' }}>
                                            <List
                                                size="small"
                                                dataSource={membersOf(folder)}
                                                locale={{ emptyText: 'Chưa có thành viên.' }}
                                                renderItem={({ user, role }) => (
                                                    <List.Item
                                                        className="disk-folder-member"
                                                        key={`${user.id}-${role}`}
                                                    >
                                                        <Typography.Text>
                                                            {user.name} ({user.username})
                                                        </Typography.Text>
                                                        <Space wrap>
                                                            <Select
                                                                aria-label={`Vai trò của ${user.username}`}
                                                                value={role}
                                                                onChange={(value: FolderRole) =>
                                                                    setMember(folder.id, user.id, value)
                                                                }
                                                                style={{ width: 160 }}
                                                                options={(Object.keys(ROLE_LABEL) as FolderRole[]).map(
                                                                    (value) => ({ value, label: ROLE_LABEL[value] }),
                                                                )}
                                                            />
                                                            <Button
                                                                danger
                                                                onClick={() => setMember(folder.id, user.id, null)}
                                                            >
                                                                Gỡ
                                                            </Button>
                                                        </Space>
                                                    </List.Item>
                                                )}
                                            />
                                            <Space wrap className="disk-folder-assign">
                                                <Select
                                                    aria-label={`Người dùng cho ${folder.name}`}
                                                    value={pick.userId}
                                                    onChange={(value: string) =>
                                                        setPicks((prev) => ({
                                                            ...prev,
                                                            [folder.id]: { ...pick, userId: value },
                                                        }))
                                                    }
                                                    style={{ width: 200 }}
                                                    options={[
                                                        { value: '', label: 'Chọn người dùng' },
                                                        ...users.map((u) => ({
                                                            value: String(u.id),
                                                            label: `${u.name} (${u.username})`,
                                                        })),
                                                    ]}
                                                />
                                                <Select
                                                    aria-label={`Vai trò mới cho ${folder.name}`}
                                                    value={pick.role}
                                                    onChange={(value: FolderRole) =>
                                                        setPicks((prev) => ({
                                                            ...prev,
                                                            [folder.id]: { ...pick, role: value },
                                                        }))
                                                    }
                                                    style={{ width: 160 }}
                                                    options={(Object.keys(ROLE_LABEL) as FolderRole[]).map((value) => ({
                                                        value,
                                                        label: ROLE_LABEL[value],
                                                    }))}
                                                />
                                                <Button
                                                    disabled={!pick.userId}
                                                    onClick={() => setMember(folder.id, Number(pick.userId), pick.role)}
                                                >
                                                    Gán
                                                </Button>
                                            </Space>
                                        </Card>
                                    </List.Item>
                                );
                            }}
                        />
                    )}
                </Space>
            </Card>
        </section>
    );
}
