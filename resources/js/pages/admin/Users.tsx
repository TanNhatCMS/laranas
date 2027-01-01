import { FolderOutlined } from '@ant-design/icons';
import { Alert, Button, Form, Input, InputNumber, Modal, Popconfirm, Select, Space, Tag } from 'antd';
import { usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import AreaListing, { formatTime, type Column } from '../../components/AreaListing';
import UserAccessModal, { type AssignableRole } from '../../components/access/UserAccessModal';
import Spinner from '../../components/Spinner';
import { useAccess } from '../../lib/access';
import { apiPost, convertBytes } from '../../lib/api';
import type { Folder, GlobalRole } from '../../types/models';

interface UserRow {
    id: number;
    name: string;
    username: string;
    role?: GlobalRole;
    /** Vai trò tùy chỉnh đang có. */
    extra_roles?: { id: number; name: string }[];
    disabled_at?: string | null;
    created_at?: string | null;
}

interface Usage {
    user_id: number;
    used_bytes: number;
    quota_bytes: number;
    file_count: number;
}

const GIB = 1024 ** 3;

type NewUser = {
    name: string;
    username: string;
    password: string;
    password_confirmation: string;
};

type EditUserForm = {
    name: string;
    username: string;
    password?: string;
};

const ROLE_OPTIONS: { value: GlobalRole; label: string }[] = [
    { value: 'member', label: 'Thành viên' },
    { value: 'manager', label: 'Quản lý' },
    { value: 'admin', label: 'Admin' },
];

const required = (message: string) => [{ required: true, message }];

/** Danh sách người dùng: lọc, sắp xếp, tạo mới, phân quyền, hạn mức, khóa, sửa, xóa và xem thư mục. Phân quyền chỉ admin làm được. */
export default function Users() {
    const { isAdmin, can } = useAccess();
    const canManage = can('users.manage');
    const { url } = usePage();
    const [roleId, setRoleId] = useState(() => new URLSearchParams(url.split('?')[1]).get('role') ?? undefined);
    const [roles, setRoles] = useState<AssignableRole[]>([]);
    const [accessUser, setAccessUser] = useState<UserRow | null>(null);
    const [name, setName] = useState('');
    const [sort, setSort] = useState('-created_at');
    const [refreshKey, setRefreshKey] = useState(0);
    const [notice, setNotice] = useState('');
    const [pageError, setPageError] = useState('');

    const [createOpen, setCreateOpen] = useState(false);
    const [createForm] = Form.useForm<NewUser>();
    const [createError, setCreateError] = useState('');
    const [creating, setCreating] = useState(false);

    const [editing, setEditing] = useState<UserRow | null>(null);
    const [editForm] = Form.useForm<EditUserForm>();
    const [editError, setEditError] = useState('');
    const [savingEdit, setSavingEdit] = useState(false);

    const [viewingFolders, setViewingFolders] = useState<UserRow | null>(null);
    const [userFolders, setUserFolders] = useState<Folder[]>([]);
    const [loadingFolders, setLoadingFolders] = useState(false);
    const [folderError, setFolderError] = useState('');

    const [quotaUser, setQuotaUser] = useState<UserRow | null>(null);
    const [usage, setUsage] = useState<Usage | null>(null);
    const [quotaGib, setQuotaGib] = useState<number | null>(null);
    const [quotaError, setQuotaError] = useState('');
    const [savingQuota, setSavingQuota] = useState(false);

    // Danh sách vai trò chỉ admin đọc được; lỗi ở đây chỉ làm bộ lọc trống nên báo rồi thôi.
    useEffect(() => {
        if (!isAdmin) return;
        apiPost<{ roles: AssignableRole[] }>('/api/v1/admin/roles')
            .then((res) => {
                if (res.success) setRoles(res.data?.roles ?? []);
                else setPageError(res.message ?? 'Không tải được danh sách vai trò.');
            })
            .catch((err: unknown) => {
                setPageError(err instanceof Error ? err.message : 'Không tải được danh sách vai trò.');
            });
    }, [isAdmin]);

    /** Máy chủ chỉ cho admin sửa tài khoản có vai trò hệ thống. */
    const isProtected = (user: UserRow) =>
        !isAdmin && ((user.role ?? 'member') !== 'member' || (user.extra_roles?.length ?? 0) > 0);

    function closeCreateModal() {
        setCreateOpen(false);
        setCreateError('');
    }

    function closeEditModal() {
        setEditing(null);
        setEditError('');
    }

    async function createUser(values: NewUser) {
        setCreateError('');
        setCreating(true);
        try {
            const res = await apiPost('/api/v1/auth/register', values);
            if (res.success) {
                createForm.resetFields();
                closeCreateModal();
                setRefreshKey((k) => k + 1);
                setPageError('');
                setNotice('Tạo người dùng mới thành công');
            } else {
                setCreateError(res.message ?? 'Không tạo được người dùng.');
            }
        } catch (err) {
            setCreateError(err instanceof Error ? err.message : 'Không tạo được người dùng.');
        } finally {
            setCreating(false);
        }
    }

    async function changeRole(user: UserRow, role: GlobalRole) {
        setPageError('');
        setNotice('');
        try {
            const res = await apiPost('/api/v1/admin/users/set-role', { user_id: user.id, role });
            if (res.success) {
                setNotice('Đã đổi vai trò.');
                setRefreshKey((k) => k + 1);
            } else {
                setPageError(res.message ?? 'Không đổi được vai trò.');
            }
        } catch (err) {
            setPageError(err instanceof Error ? err.message : 'Không đổi được vai trò.');
        }
    }

    function openEditModal(user: UserRow) {
        setEditing(user);
        setEditError('');
        editForm.setFieldsValue({ name: user.name, username: user.username, password: '' });
    }

    async function saveEdit(values: EditUserForm) {
        if (!editing) return;
        setEditError('');
        setSavingEdit(true);
        try {
            const body: Record<string, unknown> = {
                id: editing.id,
                name: values.name,
                username: values.username,
            };
            if (values.password) body.password = values.password;
            const res = await apiPost('/api/v1/admin/edit-user', body);
            if (res.success) {
                closeEditModal();
                setPageError('');
                setNotice('Đã cập nhật người dùng.');
                setRefreshKey((k) => k + 1);
            } else {
                setEditError(res.message ?? 'Không cập nhật được.');
            }
        } catch (err) {
            setEditError(err instanceof Error ? err.message : 'Không cập nhật được.');
        } finally {
            setSavingEdit(false);
        }
    }

    async function deleteUser(user: UserRow) {
        setPageError('');
        setNotice('');
        try {
            const res = await apiPost('/api/v1/admin/delete-user', { id: user.id });
            if (res.success) {
                setNotice('Đã xóa người dùng.');
                setRefreshKey((k) => k + 1);
            } else {
                setPageError(res.message ?? 'Không xóa được người dùng.');
            }
        } catch (err) {
            setPageError(err instanceof Error ? err.message : 'Không xóa được người dùng.');
        }
    }

    async function toggleLock(user: UserRow) {
        setPageError('');
        setNotice('');
        const locked = !user.disabled_at;
        try {
            const res = await apiPost('/api/v1/admin/users/lock', { user_id: user.id, locked });
            if (res.success) {
                setNotice(res.message ?? (locked ? 'Đã khóa tài khoản.' : 'Đã mở khóa tài khoản.'));
                setRefreshKey((k) => k + 1);
            } else {
                setPageError(res.message ?? 'Không đổi được trạng thái tài khoản.');
            }
        } catch (err) {
            setPageError(err instanceof Error ? err.message : 'Không đổi được trạng thái tài khoản.');
        }
    }

    async function openQuota(user: UserRow) {
        setQuotaUser(user);
        setUsage(null);
        setQuotaGib(null);
        setQuotaError('');
        try {
            const res = await apiPost<Usage>('/api/v1/admin/quota/show', { user_id: user.id });
            if (res.success && res.data) {
                setUsage(res.data);
                setQuotaGib(Math.round((res.data.quota_bytes / GIB) * 100) / 100);
            } else {
                setQuotaError(res.message ?? 'Không tải được dung lượng.');
            }
        } catch (err) {
            setQuotaError(err instanceof Error ? err.message : 'Không tải được dung lượng.');
        }
    }

    async function saveQuota() {
        if (!quotaUser || quotaGib === null) return;
        setQuotaError('');
        setSavingQuota(true);
        try {
            const res = await apiPost<Usage>('/api/v1/admin/quota/set', {
                user_id: quotaUser.id,
                quota_bytes: Math.round(quotaGib * GIB),
            });
            if (res.success) {
                setQuotaUser(null);
                setNotice('Đã cập nhật hạn mức dung lượng.');
            } else {
                setQuotaError(res.message ?? 'Không lưu được hạn mức.');
            }
        } catch (err) {
            setQuotaError(err instanceof Error ? err.message : 'Không lưu được hạn mức.');
        } finally {
            setSavingQuota(false);
        }
    }

    async function recalculateQuota() {
        if (!quotaUser) return;
        setQuotaError('');
        try {
            const res = await apiPost('/api/v1/admin/quota/recalculate', { user_id: quotaUser.id });
            if (!res.success) {
                setQuotaError(res.message ?? 'Không tính lại được dung lượng.');
                return;
            }
            await openQuota(quotaUser);
        } catch (err) {
            setQuotaError(err instanceof Error ? err.message : 'Không tính lại được dung lượng.');
        }
    }

    async function recalculateAll() {
        setPageError('');
        setNotice('');
        try {
            const res = await apiPost<{ users: unknown[] }>('/api/v1/admin/quota/recalculate', {});
            if (res.success) {
                setNotice(`Đã tính lại dung lượng cho ${res.data?.users.length ?? 0} người dùng.`);
            } else {
                setPageError(res.message ?? 'Không tính lại được dung lượng.');
            }
        } catch (err) {
            setPageError(err instanceof Error ? err.message : 'Không tính lại được dung lượng.');
        }
    }

    async function viewFolders(user: UserRow) {
        setViewingFolders(user);
        setUserFolders([]);
        setFolderError('');
        setLoadingFolders(true);
        try {
            const res = await apiPost<{ folders: Folder[] }>('/api/v1/admin/list-folder-of-user', {
                user_id: user.id,
            });
            if (res.success && res.data) {
                setUserFolders(res.data.folders ?? []);
            } else {
                setFolderError(res.message ?? 'Không tải được thư mục của người dùng.');
            }
        } catch (err) {
            setFolderError(err instanceof Error ? err.message : 'Không tải được thư mục của người dùng.');
        } finally {
            setLoadingFolders(false);
        }
    }

    const columns: Column<UserRow>[] = [
        { header: 'ID', cell: (r) => r.id },
        { header: 'Họ tên', cell: (r) => r.name },
        { header: 'Username', cell: (r) => r.username },
        {
            header: 'Vai trò',
            cell: (r) => (
                <Space size="small" wrap>
                    <Select<GlobalRole>
                        size="small"
                        aria-label={`Vai trò của ${r.username}`}
                        value={r.role ?? 'member'}
                        options={ROLE_OPTIONS}
                        disabled={!isAdmin}
                        onChange={(role) => void changeRole(r, role)}
                        style={{ minWidth: 120 }}
                    />
                    {(r.extra_roles ?? []).map((role) => (
                        <Tag key={role.id} color="green">
                            {role.name}
                        </Tag>
                    ))}
                </Space>
            ),
        },
        {
            header: 'Trạng thái',
            cell: (r) =>
                r.disabled_at ? (
                    <Tag color="red" title={`Khóa lúc ${formatTime(r.disabled_at)}`}>
                        Đã khóa
                    </Tag>
                ) : (
                    <Tag color="green">Hoạt động</Tag>
                ),
        },
        { header: 'Tạo lúc', cell: (r) => formatTime(r.created_at) },
        {
            header: 'Thao tác',
            cell: (r) => (
                <Space size="small">
                    <Button size="small" onClick={() => void viewFolders(r)}>
                        Thư mục
                    </Button>
                    <Button size="small" onClick={() => void openQuota(r)}>
                        Dung lượng
                    </Button>
                    {isAdmin && (
                        <Button
                            size="small"
                            disabled={r.role === 'admin'}
                            title={r.role === 'admin' ? 'Admin luôn có đủ quyền' : undefined}
                            onClick={() => setAccessUser(r)}
                        >
                            Quyền
                        </Button>
                    )}
                    {canManage && (
                        <>
                            <Button size="small" disabled={isProtected(r)} onClick={() => openEditModal(r)}>
                                Sửa
                            </Button>
                            <Popconfirm
                                disabled={isProtected(r)}
                                title={
                                    r.disabled_at
                                        ? `Mở khóa tài khoản "${r.username}"?`
                                        : `Khóa "${r.username}"? Người này bị đăng xuất khỏi mọi thiết bị và không đăng nhập được nữa.`
                                }
                                okText={r.disabled_at ? 'Mở khóa' : 'Khóa'}
                                cancelText="Hủy"
                                okButtonProps={{ danger: !r.disabled_at }}
                                onConfirm={() => void toggleLock(r)}
                            >
                                <Button size="small" disabled={isProtected(r)}>
                                    {r.disabled_at ? 'Mở khóa' : 'Khóa'}
                                </Button>
                            </Popconfirm>
                            <Popconfirm
                                disabled={isProtected(r)}
                                title={`Xóa người dùng "${r.name}" (${r.username})?`}
                                okText="Xóa"
                                cancelText="Hủy"
                                okButtonProps={{ danger: true }}
                                onConfirm={() => void deleteUser(r)}
                            >
                                <Button size="small" danger disabled={isProtected(r)}>
                                    Xóa
                                </Button>
                            </Popconfirm>
                        </>
                    )}
                </Space>
            ),
        },
    ];

    return (
        <>
            <AreaListing<UserRow>
                soft
                title="Người dùng"
                endpoint="/api/v1/admin/users"
                dataKey="users"
                columns={columns}
                params={{ 'filter[name]': name.trim() || undefined, sort, role_id: roleId }}
                refreshKey={refreshKey}
                toolbar={
                    <>
                        <Input
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            placeholder="Tìm theo tên…"
                            aria-label="Tìm theo tên"
                            style={{ width: 220 }}
                        />
                        <Select
                            aria-label="Sắp xếp"
                            value={sort}
                            onChange={setSort}
                            style={{ width: 150 }}
                            options={[
                                { value: '-created_at', label: 'Mới nhất' },
                                { value: 'created_at', label: 'Cũ nhất' },
                                { value: 'name', label: 'Tên A-Z' },
                                { value: '-name', label: 'Tên Z-A' },
                            ]}
                        />
                        {isAdmin && (
                            <Select
                                aria-label="Lọc theo vai trò"
                                allowClear
                                placeholder="Mọi vai trò"
                                value={roleId}
                                onChange={(value) => setRoleId(value)}
                                style={{ width: 170 }}
                                options={roles.map((role) => ({ value: String(role.id), label: role.name }))}
                            />
                        )}
                        {canManage && (
                            <>
                                <Button
                                    type="primary"
                                    onClick={() => {
                                        setNotice('');
                                        setPageError('');
                                        setCreateOpen(true);
                                    }}
                                >
                                    Tạo người dùng
                                </Button>
                                <Button onClick={() => void recalculateAll()}>Tính lại dung lượng</Button>
                            </>
                        )}
                        {notice && (
                            <span role="status" className="notice" data-tone="success">
                                {notice}
                            </span>
                        )}
                        {pageError && (
                            <span role="alert" className="notice" data-tone="danger">
                                {pageError}
                            </span>
                        )}
                    </>
                }
                emptyText="Không có người dùng nào."
            />

            {accessUser && (
                <UserAccessModal
                    user={accessUser}
                    roles={roles}
                    onClose={() => setAccessUser(null)}
                    onSaved={() => {
                        setAccessUser(null);
                        setPageError('');
                        setNotice('Đã cập nhật vai trò và quyền.');
                        setRefreshKey((k) => k + 1);
                    }}
                />
            )}

            <Modal
                open={createOpen}
                title="Tạo người dùng"
                okText="Tạo người dùng"
                cancelText="Hủy"
                confirmLoading={creating}
                onOk={() => createForm.submit()}
                onCancel={closeCreateModal}
                destroyOnHidden
            >
                <Form form={createForm} layout="vertical" onFinish={createUser} preserve={false}>
                    <Form.Item name="name" label="Họ tên" rules={required('Vui lòng nhập họ tên')}>
                        <Input autoFocus />
                    </Form.Item>
                    <Form.Item name="username" label="Tên đăng nhập" rules={required('Vui lòng nhập tên đăng nhập')}>
                        <Input autoComplete="username" autoCapitalize="none" />
                    </Form.Item>
                    <Form.Item name="password" label="Mật khẩu" rules={required('Vui lòng nhập mật khẩu')}>
                        <Input.Password autoComplete="new-password" />
                    </Form.Item>
                    {/* ponytail: match check left to backend `confirmed` rule; add a Form validator if round-trips annoy */}
                    <Form.Item
                        name="password_confirmation"
                        label="Nhập lại mật khẩu"
                        dependencies={['password']}
                        rules={required('Vui lòng nhập lại mật khẩu')}
                    >
                        <Input.Password autoComplete="new-password" />
                    </Form.Item>
                    {createError && <Alert type="error" showIcon title={createError} className="mb-3" />}
                </Form>
            </Modal>

            <Modal
                open={editing !== null}
                title={editing ? `Sửa người dùng #${editing.id}` : 'Sửa người dùng'}
                okText="Lưu"
                cancelText="Hủy"
                confirmLoading={savingEdit}
                onOk={() => editForm.submit()}
                onCancel={closeEditModal}
                destroyOnHidden
            >
                <Form form={editForm} layout="vertical" onFinish={saveEdit} preserve={false}>
                    <Form.Item name="name" label="Họ tên" rules={required('Vui lòng nhập họ tên')}>
                        <Input autoFocus />
                    </Form.Item>
                    <Form.Item name="username" label="Username" rules={required('Vui lòng nhập username')}>
                        <Input autoComplete="username" autoCapitalize="none" />
                    </Form.Item>
                    <Form.Item name="password" label="Mật khẩu mới" extra="Để trống để giữ nguyên.">
                        <Input.Password autoComplete="new-password" />
                    </Form.Item>
                    {editError && <Alert type="error" showIcon title={editError} className="mb-3" />}
                </Form>
            </Modal>

            <Modal
                open={quotaUser !== null}
                title={quotaUser ? `Dung lượng của ${quotaUser.name} (${quotaUser.username})` : 'Dung lượng'}
                okText="Lưu hạn mức"
                cancelText="Đóng"
                confirmLoading={savingQuota}
                okButtonProps={{
                    disabled: usage === null || quotaGib === null || (quotaUser !== null && isProtected(quotaUser)),
                    hidden: !canManage,
                }}
                onOk={() => void saveQuota()}
                onCancel={() => setQuotaUser(null)}
                destroyOnHidden
            >
                {quotaError && <Alert type="error" showIcon title={quotaError} className="mb-3" />}
                {usage === null ? (
                    !quotaError && <Spinner />
                ) : (
                    <div className="stack">
                        <p className="text-sm">
                            Đã dùng {convertBytes(usage.used_bytes)} / {convertBytes(usage.quota_bytes)} (
                            {usage.file_count} tệp)
                        </p>
                        {canManage && (
                            <>
                                <label className="text-sm" htmlFor="quota-gib">
                                    Hạn mức mới (GiB)
                                </label>
                                <InputNumber
                                    id="quota-gib"
                                    min={0}
                                    step={1}
                                    value={quotaGib}
                                    onChange={(value) => setQuotaGib(value)}
                                    style={{ width: '100%' }}
                                />
                                <Button size="small" onClick={() => void recalculateQuota()}>
                                    Tính lại dung lượng đã dùng
                                </Button>
                            </>
                        )}
                    </div>
                )}
            </Modal>

            <Modal
                open={viewingFolders !== null}
                title={
                    viewingFolders
                        ? `Thư mục của ${viewingFolders.name} (${viewingFolders.username})`
                        : 'Thư mục người dùng'
                }
                footer={null}
                onCancel={() => setViewingFolders(null)}
                destroyOnHidden
            >
                {loadingFolders ? (
                    <Spinner />
                ) : folderError ? (
                    <Alert type="error" showIcon title={folderError} />
                ) : userFolders.length === 0 ? (
                    <p className="text-sm text-gray-500">
                        Không có thư mục nào (hoặc là admin — có quyền tất cả thư mục).
                    </p>
                ) : (
                    <ul className="divide-y divide-gray-200">
                        {userFolders.map((f) => (
                            <li key={f.id} className="flex items-center justify-between py-2 text-sm">
                                <span className="flex items-center gap-2 font-medium">
                                    <FolderOutlined aria-hidden="true" />
                                    {f.name}
                                </span>
                                <span className="text-gray-500">
                                    {f.role ?? ''} {f.breadcrumb ? `— ${f.breadcrumb}` : ''}
                                </span>
                            </li>
                        ))}
                    </ul>
                )}
            </Modal>
        </>
    );
}
