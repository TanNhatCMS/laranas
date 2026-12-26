import { Alert, Button, Form, Input, Modal, Popconfirm, Select, Space, Table, Tag, Typography } from 'antd';
import { useCallback, useEffect, useMemo, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { apiPost } from '../../lib/api';

interface RoleRef {
    id: number;
    name: string;
}

interface PermissionRow {
    id: number;
    name: string;
    guard_name: string;
    is_folder: boolean;
    roles_count: number;
    users_count: number;
    roles: RoleRef[];
    created_at?: string | null;
}

type PermissionFilter = 'all' | 'custom' | 'folder';

interface PermissionFormValues {
    name: string;
}

export default function Permissions() {
    const [permissions, setPermissions] = useState<PermissionRow[]>([]);
    const [loading, setLoading] = useState(true);
    const [search, setSearch] = useState('');
    const [kind, setKind] = useState<PermissionFilter>('all');
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');

    const [editOpen, setEditOpen] = useState(false);
    const [editing, setEditing] = useState<PermissionRow | null>(null);
    const [saving, setSaving] = useState(false);
    const [formError, setFormError] = useState('');
    const [form] = Form.useForm<PermissionFormValues>();

    const [deleting, setDeleting] = useState<number | null>(null);

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const res = await apiPost<{ permissions: PermissionRow[] }>('/api/v1/admin/permissions', {
                search: search.trim() || undefined,
            });
            if (res.success) setPermissions(res.data?.permissions ?? []);
            else setError(res.message ?? 'Không tải được danh sách quyền.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách quyền.');
        } finally {
            setLoading(false);
        }
    }, [search]);

    useEffect(() => {
        void load();
    }, [load]);

    const filteredPermissions = useMemo(() => {
        return permissions.filter((p) => {
            if (kind === 'folder') return p.is_folder;
            if (kind === 'custom') return !p.is_folder;
            return true;
        });
    }, [permissions, kind]);

    function openCreate() {
        setEditing(null);
        setFormError('');
        form.setFieldsValue({ name: '' });
        setEditOpen(true);
    }

    function openRename(perm: PermissionRow) {
        setEditing(perm);
        setFormError('');
        form.setFieldsValue({ name: perm.name });
        setEditOpen(true);
    }

    async function savePermission(values: PermissionFormValues) {
        setSaving(true);
        setFormError('');
        try {
            const path = editing ? '/api/v1/admin/permissions/update' : '/api/v1/admin/permissions/create';
            const payload = editing
                ? { id: editing.id, name: values.name.trim() }
                : { name: values.name.trim() };
            const res = await apiPost(path, payload);
            if (!res.success) {
                setFormError(res.message ?? 'Không lưu được quyền.');
                return;
            }
            setEditOpen(false);
            setNotice(editing ? 'Đã cập nhật tên quyền.' : 'Đã tạo quyền mới.');
            await load();
        } catch (err) {
            setFormError(err instanceof Error ? err.message : 'Không lưu được quyền.');
        } finally {
            setSaving(false);
        }
    }

    async function removePermission(perm: PermissionRow) {
        setError('');
        setNotice('');
        setDeleting(perm.id);
        try {
            const res = await apiPost('/api/v1/admin/permissions/delete', { id: perm.id });
            if (!res.success) {
                setError(res.message ?? 'Không xóa được quyền.');
                return;
            }
            setNotice(`Đã xóa quyền "${perm.name}".`);
            await load();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được quyền.');
        } finally {
            setDeleting(null);
        }
    }

    return (
        <AdminShell
            title="Quản lý quyền"
            description="Quản lý danh mục quyền hạn và theo dõi các vai trò đang sử dụng từng quyền."
            actions={
                <Button type="primary" onClick={openCreate}>
                    Thêm quyền
                </Button>
            }
        >
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {notice && (
                <Alert
                    type="success"
                    showIcon
                    title={notice}
                    closable
                    onClose={() => setNotice('')}
                    style={{ marginBottom: 16 }}
                />
            )}

            <Space wrap style={{ marginBottom: 16 }}>
                <Input.Search
                    allowClear
                    placeholder="Tìm tên quyền..."
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    style={{ width: 260 }}
                />
                <Select<PermissionFilter>
                    value={kind}
                    onChange={setKind}
                    style={{ width: 180 }}
                    options={[
                        { value: 'all', label: 'Tất cả loại' },
                        { value: 'custom', label: 'Tùy chỉnh' },
                        { value: 'folder', label: 'Thư mục' },
                    ]}
                />
            </Space>

            <Table<PermissionRow>
                rowKey="id"
                loading={loading}
                dataSource={filteredPermissions}
                pagination={{ pageSize: 20, showSizeChanger: false }}
                locale={{ emptyText: 'Chưa có quyền nào.' }}
                columns={[
                    {
                        title: 'Quyền',
                        dataIndex: 'name',
                        render: (name: string, row) => (
                            <Space size="small">
                                <Typography.Text strong>{name}</Typography.Text>
                                {row.is_folder ? <Tag color="blue">Thư mục</Tag> : <Tag color="green">Tùy chỉnh</Tag>}
                            </Space>
                        ),
                    },
                    {
                        title: 'Vai trò đang gán',
                        dataIndex: 'roles',
                        render: (roles: RoleRef[]) =>
                            roles.length === 0 ? (
                                <Typography.Text type="secondary">Chưa gán cho vai trò nào</Typography.Text>
                            ) : (
                                <Space wrap size={[4, 4]}>
                                    {roles.slice(0, 6).map((r) => (
                                        <Tag key={r.id}>{r.name}</Tag>
                                    ))}
                                    {roles.length > 6 && <Tag>+{roles.length - 6}</Tag>}
                                </Space>
                            ),
                    },
                    {
                        title: 'Gán trực tiếp',
                        dataIndex: 'users_count',
                        width: 120,
                        render: (count: number) => <Tag>{count} người dùng</Tag>,
                    },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        width: 170,
                        render: (_: unknown, row) => (
                            <Space size="small">
                                <Button size="small" disabled={row.is_folder} onClick={() => openRename(row)}>
                                    Đổi tên
                                </Button>
                                <Popconfirm
                                    title={`Xóa quyền "${row.name}"?`}
                                    description="Thao tác này sẽ gỡ quyền khỏi mọi vai trò và người dùng."
                                    okText="Xóa"
                                    cancelText="Hủy"
                                    okButtonProps={{ danger: true }}
                                    disabled={row.is_folder}
                                    onConfirm={() => void removePermission(row)}
                                >
                                    <Button
                                        size="small"
                                        danger
                                        disabled={row.is_folder}
                                        loading={deleting === row.id}
                                    >
                                        Xóa
                                    </Button>
                                </Popconfirm>
                            </Space>
                        ),
                    },
                ]}
            />

            <Modal
                open={editOpen}
                title={editing ? `Đổi tên quyền "${editing.name}"` : 'Thêm quyền mới'}
                onCancel={() => setEditOpen(false)}
                onOk={() => form.submit()}
                okText="Lưu"
                cancelText="Hủy"
                confirmLoading={saving}
                destroyOnHidden
            >
                {formError && <Alert type="error" showIcon title={formError} style={{ marginBottom: 16 }} />}
                <Form form={form} layout="vertical" onFinish={(values) => void savePermission(values)}>
                    <Form.Item
                        name="name"
                        label="Tên quyền"
                        rules={[{ required: true, whitespace: true, message: 'Vui lòng nhập tên quyền.' }]}
                    >
                        <Input placeholder="vd: users.export, reports.view" />
                    </Form.Item>
                </Form>
            </Modal>
        </AdminShell>
    );
}
