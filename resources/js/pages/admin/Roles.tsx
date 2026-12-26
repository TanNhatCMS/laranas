import { KeyOutlined } from '@ant-design/icons';
import { Alert, Button, Form, Input, Modal, Popconfirm, Select, Space, Table, Tag, Typography } from 'antd';
import { useEffect, useMemo, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { apiPost } from '../../lib/api';
import { CATALOG_PAGE_SIZE, useAdminCatalog } from '../../lib/useAdminCatalog';

interface PermissionRef {
    id: number;
    name: string;
}

interface RoleRow {
    id: number;
    name: string;
    guard_name: string;
    is_system: boolean;
    is_folder: boolean;
    users_count: number;
    permissions: PermissionRef[];
    created_at?: string | null;
}

type RoleFilter = 'all' | 'system' | 'custom' | 'folder';

interface RoleFormValues {
    name: string;
    permission_ids?: number[];
}

const OPTIONS_FAILURE = 'Không tải được danh sách quyền để gán.';

export default function Roles() {
    const { rows, total, page, setPage, search, setSearch, kind, setKind, loading, error, setError, reload } =
        useAdminCatalog<RoleRow, RoleFilter>('roles', 'all', 'Không tải được danh sách vai trò.');
    const [allPermissions, setAllPermissions] = useState<PermissionRef[]>([]);
    const [hiddenOptions, setHiddenOptions] = useState(0);
    const [optionsError, setOptionsError] = useState('');
    const [notice, setNotice] = useState('');

    const [editOpen, setEditOpen] = useState(false);
    const [editing, setEditing] = useState<RoleRow | null>(null);
    const [saving, setSaving] = useState(false);
    const [formError, setFormError] = useState('');
    const [form] = Form.useForm<RoleFormValues>();

    const [permRole, setPermRole] = useState<RoleRow | null>(null);
    const [selectedPermIds, setSelectedPermIds] = useState<number[]>([]);
    const [savingPerms, setSavingPerms] = useState(false);
    const [permError, setPermError] = useState('');

    const [deleting, setDeleting] = useState<number | null>(null);

    // Chỉ quyền tùy chỉnh gán được cho vai trò; quyền thư mục đi theo thành viên của thư mục.
    useEffect(() => {
        let active = true;
        apiPost<{ permissions: PermissionRef[]; total: number }>('/api/v1/admin/permissions', {
            kind: 'custom',
            per_page: 500,
        })
            .then((res) => {
                if (!active) return;
                if (res.success) {
                    const loaded = res.data?.permissions ?? [];
                    setAllPermissions(loaded);
                    setHiddenOptions(Math.max(0, (res.data?.total ?? 0) - loaded.length));
                } else setOptionsError(res.message ?? OPTIONS_FAILURE);
            })
            .catch((err: unknown) => {
                if (active) setOptionsError(err instanceof Error ? err.message : OPTIONS_FAILURE);
            });
        return () => {
            active = false;
        };
    }, []);

    const permissionOptions = useMemo(() => {
        // Quyền vai trò đang có luôn hiện tên, kể cả khi nằm ngoài số quyền tải sẵn.
        const byId = new Map(allPermissions.map((p) => [p.id, p.name]));
        for (const p of permRole?.permissions ?? []) {
            if (!p.name.startsWith('Folder.')) byId.set(p.id, p.name);
        }
        return [...byId].map(([value, label]) => ({ value, label }));
    }, [allPermissions, permRole]);

    function openCreate() {
        setEditing(null);
        setFormError('');
        form.setFieldsValue({ name: '', permission_ids: [] });
        setEditOpen(true);
    }

    function openRename(role: RoleRow) {
        setEditing(role);
        setFormError('');
        form.setFieldsValue({ name: role.name });
        setEditOpen(true);
    }

    async function saveRole(values: RoleFormValues) {
        setSaving(true);
        setFormError('');
        try {
            const path = editing ? '/api/v1/admin/roles/update' : '/api/v1/admin/roles/create';
            const payload = editing
                ? { id: editing.id, name: values.name.trim() }
                : { name: values.name.trim(), permission_ids: values.permission_ids ?? [] };
            const res = await apiPost(path, payload);
            if (!res.success) {
                setFormError(res.message ?? 'Không lưu được vai trò.');
                return;
            }
            setEditOpen(false);
            setNotice(editing ? 'Đã cập nhật tên vai trò.' : 'Đã tạo vai trò mới.');
            reload();
        } catch (err) {
            setFormError(err instanceof Error ? err.message : 'Không lưu được vai trò.');
        } finally {
            setSaving(false);
        }
    }

    function openPermissionsModal(role: RoleRow) {
        setPermRole(role);
        setSelectedPermIds(role.permissions.filter((p) => !p.name.startsWith('Folder.')).map((p) => p.id));
        setPermError('');
    }

    async function savePermissions() {
        if (!permRole) return;
        setSavingPerms(true);
        setPermError('');
        try {
            const res = await apiPost('/api/v1/admin/roles/sync-permissions', {
                id: permRole.id,
                permission_ids: selectedPermIds,
            });
            if (!res.success) {
                setPermError(res.message ?? 'Không cập nhật được quyền của vai trò.');
                return;
            }
            setPermRole(null);
            setNotice(`Đã cập nhật quyền cho vai trò "${permRole.name}".`);
            reload();
        } catch (err) {
            setPermError(err instanceof Error ? err.message : 'Không cập nhật được quyền của vai trò.');
        } finally {
            setSavingPerms(false);
        }
    }

    async function removeRole(role: RoleRow) {
        setError('');
        setNotice('');
        setDeleting(role.id);
        try {
            const res = await apiPost('/api/v1/admin/roles/delete', { id: role.id });
            if (!res.success) {
                setError(res.message ?? 'Không xóa được vai trò.');
                return;
            }
            setNotice(`Đã xóa vai trò "${role.name}".`);
            reload();
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không xóa được vai trò.');
        } finally {
            setDeleting(null);
        }
    }

    return (
        <AdminShell
            title="Quản lý vai trò"
            description="Tạo, chỉnh sửa vai trò và gán quyền hạn cho từng vai trò trong hệ thống."
            actions={
                <Button type="primary" onClick={openCreate}>
                    Thêm vai trò
                </Button>
            }
        >
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {optionsError && <Alert type="error" showIcon title={optionsError} style={{ marginBottom: 16 }} />}
            {hiddenOptions > 0 && (
                <Alert
                    type="warning"
                    showIcon
                    title={`Còn ${hiddenOptions} quyền tùy chỉnh không hiện trong danh sách gán quyền.`}
                    style={{ marginBottom: 16 }}
                />
            )}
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
                    placeholder="Tìm tên vai trò..."
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    style={{ width: 260 }}
                />
                <Select<RoleFilter>
                    value={kind}
                    onChange={setKind}
                    style={{ width: 180 }}
                    options={[
                        { value: 'all', label: 'Tất cả loại' },
                        { value: 'system', label: 'Hệ thống' },
                        { value: 'custom', label: 'Tùy chỉnh' },
                        { value: 'folder', label: 'Thư mục' },
                    ]}
                />
            </Space>

            <Table<RoleRow>
                rowKey="id"
                loading={loading}
                dataSource={rows}
                pagination={{
                    current: page,
                    pageSize: CATALOG_PAGE_SIZE,
                    total,
                    showSizeChanger: false,
                    onChange: setPage,
                }}
                locale={{ emptyText: 'Chưa có vai trò nào.' }}
                columns={[
                    {
                        title: 'Vai trò',
                        dataIndex: 'name',
                        render: (name: string, row) => (
                            <Space size="small">
                                <Typography.Text strong>{name}</Typography.Text>
                                {row.is_system && <Tag color="red">Hệ thống</Tag>}
                                {row.is_folder && <Tag color="blue">Thư mục</Tag>}
                                {!row.is_system && !row.is_folder && <Tag color="green">Tùy chỉnh</Tag>}
                            </Space>
                        ),
                    },
                    {
                        title: 'Người dùng',
                        dataIndex: 'users_count',
                        width: 110,
                        render: (count: number) => <Tag>{count}</Tag>,
                    },
                    {
                        title: 'Quyền hạn',
                        dataIndex: 'permissions',
                        render: (perms: PermissionRef[]) =>
                            perms.length === 0 ? (
                                <Typography.Text type="secondary">Chưa gán quyền</Typography.Text>
                            ) : (
                                <Space wrap size={[4, 4]}>
                                    {perms.slice(0, 6).map((p) => (
                                        <Tag key={p.id}>{p.name}</Tag>
                                    ))}
                                    {perms.length > 6 && <Tag>+{perms.length - 6}</Tag>}
                                </Space>
                            ),
                    },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        width: 260,
                        render: (_: unknown, row) => {
                            const locked = row.is_system || row.is_folder;
                            return (
                                <Space size="small">
                                    <Button
                                        size="small"
                                        icon={<KeyOutlined />}
                                        disabled={row.is_folder || optionsError !== ''}
                                        onClick={() => openPermissionsModal(row)}
                                    >
                                        Gán quyền
                                    </Button>
                                    <Button size="small" disabled={locked} onClick={() => openRename(row)}>
                                        Đổi tên
                                    </Button>
                                    <Popconfirm
                                        title={`Xóa vai trò "${row.name}"?`}
                                        description="Thao tác này sẽ gỡ vai trò khỏi mọi người dùng liên quan."
                                        okText="Xóa"
                                        cancelText="Hủy"
                                        okButtonProps={{ danger: true }}
                                        disabled={locked}
                                        onConfirm={() => void removeRole(row)}
                                    >
                                        <Button size="small" danger disabled={locked} loading={deleting === row.id}>
                                            Xóa
                                        </Button>
                                    </Popconfirm>
                                </Space>
                            );
                        },
                    },
                ]}
            />

            <Modal
                open={editOpen}
                title={editing ? `Đổi tên vai trò "${editing.name}"` : 'Thêm vai trò mới'}
                onCancel={() => setEditOpen(false)}
                onOk={() => form.submit()}
                okText="Lưu"
                cancelText="Hủy"
                confirmLoading={saving}
                destroyOnHidden
            >
                {formError && <Alert type="error" showIcon title={formError} style={{ marginBottom: 16 }} />}
                <Form form={form} layout="vertical" onFinish={(values) => void saveRole(values)}>
                    <Form.Item
                        name="name"
                        label="Tên vai trò"
                        rules={[{ required: true, whitespace: true, message: 'Vui lòng nhập tên vai trò.' }]}
                    >
                        <Input placeholder="vd: moderator, auditor" />
                    </Form.Item>
                    {!editing && (
                        <Form.Item name="permission_ids" label="Quyền ban đầu (tùy chọn)">
                            <Select
                                mode="multiple"
                                allowClear
                                showSearch
                                optionFilterProp="label"
                                placeholder="Chọn quyền gán cho vai trò"
                                options={permissionOptions}
                            />
                        </Form.Item>
                    )}
                </Form>
            </Modal>

            <Modal
                open={permRole !== null}
                title={permRole ? `Gán quyền cho vai trò "${permRole.name}"` : 'Gán quyền'}
                onCancel={() => setPermRole(null)}
                onOk={() => void savePermissions()}
                okText="Lưu quyền"
                cancelText="Hủy"
                confirmLoading={savingPerms}
                destroyOnHidden
            >
                {permError && <Alert type="error" showIcon title={permError} style={{ marginBottom: 16 }} />}
                <Typography.Paragraph type="secondary" style={{ marginBottom: 12 }}>
                    Chọn các quyền mà vai trò này được phép thực hiện.
                </Typography.Paragraph>
                <Select
                    mode="multiple"
                    allowClear
                    showSearch
                    optionFilterProp="label"
                    style={{ width: '100%' }}
                    placeholder="Chọn quyền..."
                    value={selectedPermIds}
                    onChange={setSelectedPermIds}
                    options={permissionOptions}
                />
            </Modal>
        </AdminShell>
    );
}
