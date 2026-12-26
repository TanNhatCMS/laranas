import { Alert, Button, Form, Input, Modal, Popconfirm, Select, Space, Table, Tag } from 'antd';
import { useCallback, useEffect, useRef, useState } from 'react';
import AdminShell from '../../components/AdminShell';
import { apiPost, convertBytes } from '../../lib/api';
import { NO_TEAM_MESSAGE } from '../../lib/team';

interface Drive {
    id: number;
    name: string;
    used_bytes: number;
    quota_bytes: number;
    file_count: number;
}

/** Số drive đã tự tạo; `limit` là null khi không giới hạn (admin). */
interface Creation {
    created: number;
    limit: number | null;
}

type GrantableRole = 'editor' | 'viewer';

interface Member {
    id: number;
    name: string;
    username: string;
    role: GrantableRole | 'admin';
    locked: boolean;
    /** Được đổi tên, đặt lại mật khẩu, khóa và mở khóa. */
    can_manage: boolean;
}

interface NewAccount {
    name: string;
    username: string;
    password: string;
    role: GrantableRole;
}

interface AccountEdit {
    name: string;
    password?: string;
}

const ROLE_OPTIONS: { value: GrantableRole; label: string }[] = [
    { value: 'editor', label: 'Chỉnh sửa' },
    { value: 'viewer', label: 'Chỉ xem' },
];

const required = (message: string) => [{ required: true, message }];

/** Nhóm của tôi: drive đang phụ trách, thành viên và tài khoản của họ. */
export default function Team({ no_team = false }: { no_team?: boolean }) {
    const [drives, setDrives] = useState<Drive[]>([]);
    /** null: chưa tải xong hoặc không được tự tạo drive. */
    const [creation, setCreation] = useState<Creation | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');

    const [drive, setDrive] = useState<Drive | null>(null);
    const [members, setMembers] = useState<Member[] | null>(null);
    const [notice, setNotice] = useState('');
    const [memberError, setMemberError] = useState('');
    const [saving, setSaving] = useState(false);
    /** Drive đang mở; câu trả lời đến muộn của drive khác bị bỏ qua. */
    const openDriveId = useRef<number | null>(null);

    const [naming, setNaming] = useState(false);
    const [driveError, setDriveError] = useState('');
    const [driveNotice, setDriveNotice] = useState('');
    const [driveForm] = Form.useForm<{ name: string }>();

    const [creating, setCreating] = useState(false);
    const [editing, setEditing] = useState<Member | null>(null);
    const [formError, setFormError] = useState('');
    const [createForm] = Form.useForm<NewAccount>();
    const [editForm] = Form.useForm<AccountEdit>();

    const loadDrives = useCallback(async () => {
        try {
            const res = await apiPost<{ drives: Drive[]; creation: Creation | null }>('/api/v1/manager/drives');
            if (res.success) {
                setError('');
                setDrives(res.data?.drives ?? []);
                setCreation(res.data?.creation ?? null);
            } else setError(res.message ?? 'Không tải được danh sách drive.');
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không tải được danh sách drive.');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void loadDrives();
    }, [loadDrives]);

    function openNaming() {
        setDriveError('');
        setDriveNotice('');
        driveForm.resetFields();
        setNaming(true);
    }

    async function createDrive({ name }: { name: string }) {
        if (saving) return;
        setDriveError('');
        setSaving(true);
        try {
            const res = await apiPost('/api/v1/manager/drives/create', { name });
            if (!res.success) {
                setDriveError(res.message ?? 'Không tạo được nhóm.');
                return;
            }
            setNaming(false);
            setDriveNotice(`Đã tạo nhóm "${name.trim()}".`);
            await loadDrives();
        } catch (err) {
            setDriveError(err instanceof Error ? err.message : 'Không tạo được nhóm.');
        } finally {
            setSaving(false);
        }
    }

    const loadMembers = useCallback(async (driveId: number) => {
        try {
            const res = await apiPost<{ members: Member[] }>('/api/v1/manager/drives/members', { drive_id: driveId });
            if (openDriveId.current !== driveId) return;
            if (res.success) setMembers(res.data?.members ?? []);
            else setMemberError(res.message ?? 'Không tải được thành viên.');
        } catch (err) {
            if (openDriveId.current !== driveId) return;
            setMemberError(err instanceof Error ? err.message : 'Không tải được thành viên.');
        }
    }, []);

    function openMembers(next: Drive) {
        openDriveId.current = next.id;
        setDrive(next);
        setMembers(null);
        setNotice('');
        setMemberError('');
        void loadMembers(next.id);
    }

    function closeMembers() {
        if (saving) return;
        openDriveId.current = null;
        setDrive(null);
    }

    /** Gửi thay đổi rồi tải lại danh sách; trả về true khi máy chủ nhận. */
    async function change(
        path: string,
        body: Record<string, unknown>,
        done: string,
        fail: (message: string) => void = setMemberError,
    ): Promise<boolean> {
        if (!drive) return false;
        setNotice('');
        fail('');
        setSaving(true);
        try {
            const res = await apiPost(path, body);
            if (!res.success) {
                fail(res.message ?? 'Không lưu được thay đổi.');
                return false;
            }
            setNotice(done);
            await loadMembers(drive.id);
            return true;
        } catch (err) {
            fail(err instanceof Error ? err.message : 'Không lưu được thay đổi.');
            return false;
        } finally {
            setSaving(false);
        }
    }

    async function createAccount(values: NewAccount) {
        if (!drive) return;
        const ok = await change(
            '/api/v1/manager/accounts/create',
            { drive_id: drive.id, ...values },
            `Đã tạo tài khoản "${values.username}".`,
            setFormError,
        );
        if (ok) setCreating(false);
    }

    async function saveAccount(values: AccountEdit) {
        if (!editing) return;
        const body: Record<string, unknown> = { user_id: editing.id, name: values.name };
        if (values.password) body.password = values.password;
        const ok = await change(
            '/api/v1/manager/accounts/update',
            body,
            `Đã cập nhật tài khoản "${editing.username}".`,
            setFormError,
        );
        if (ok) setEditing(null);
    }

    function openCreate() {
        setFormError('');
        createForm.resetFields();
        setCreating(true);
    }

    function openEdit(member: Member) {
        setFormError('');
        editForm.setFieldsValue({ name: member.name, password: '' });
        setEditing(member);
    }

    const limit = creation?.limit ?? null;
    const outOfDrives = creation !== null && limit !== null && creation.created >= limit;
    let emptyText = 'Chưa có drive dùng chung nào.';
    if (creation) emptyText = 'Chưa có nhóm nào. Bấm "Tạo nhóm" để bắt đầu.';
    else if (no_team) emptyText = NO_TEAM_MESSAGE;

    return (
        <AdminShell title="Nhóm của tôi" description="Drive bạn phụ trách, thành viên và tài khoản của họ.">
            {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
            {driveNotice && <Alert type="success" showIcon title={driveNotice} style={{ marginBottom: 16 }} />}
            {creation && (
                <Space style={{ marginBottom: 16 }} wrap>
                    <Button type="primary" disabled={outOfDrives} onClick={openNaming}>
                        Tạo nhóm
                    </Button>
                    {limit !== null && (
                        <span>
                            Đã tạo {creation.created}/{limit} nhóm.
                            {outOfDrives && ' Hãy liên hệ admin nếu cần thêm.'}
                        </span>
                    )}
                </Space>
            )}
            <Table<Drive>
                rowKey="id"
                loading={loading}
                dataSource={drives}
                pagination={false}
                scroll={{ x: 'max-content' }}
                locale={{ emptyText }}
                columns={[
                    { title: 'Tên', dataIndex: 'name', key: 'name' },
                    {
                        title: 'Đã dùng',
                        dataIndex: 'used_bytes',
                        key: 'used',
                        render: (value: number) => convertBytes(value),
                    },
                    {
                        title: 'Hạn mức',
                        dataIndex: 'quota_bytes',
                        key: 'quota',
                        render: (value: number) => convertBytes(value),
                    },
                    { title: 'Số tệp', dataIndex: 'file_count', key: 'files' },
                    {
                        title: 'Thao tác',
                        key: 'actions',
                        render: (_, row) => (
                            <Button size="small" onClick={() => openMembers(row)}>
                                Thành viên
                            </Button>
                        ),
                    },
                ]}
            />

            <Modal
                open={naming}
                title="Tạo nhóm"
                okText="Tạo"
                cancelText="Hủy"
                confirmLoading={saving}
                onOk={() => driveForm.submit()}
                cancelButtonProps={{ disabled: saving }}
                onCancel={() => !saving && setNaming(false)}
                forceRender
            >
                {driveError && <Alert type="error" showIcon title={driveError} style={{ marginBottom: 12 }} />}
                <Form<{ name: string }>
                    form={driveForm}
                    name="team-drive"
                    layout="vertical"
                    requiredMark={false}
                    onFinish={(values) => void createDrive(values)}
                >
                    <Form.Item
                        name="name"
                        label="Tên nhóm"
                        extra="Mỗi nhóm là một drive dùng chung. Bạn là quản trị drive và tự thêm thành viên."
                        rules={[
                            { required: true, whitespace: true, message: 'Vui lòng nhập tên nhóm' },
                            { max: 255, message: 'Tên nhóm dài tối đa 255 ký tự' },
                        ]}
                    >
                        <Input autoComplete="off" />
                    </Form.Item>
                </Form>
            </Modal>

            <Modal
                open={drive !== null}
                title={drive ? `Thành viên của "${drive.name}"` : 'Thành viên'}
                footer={null}
                onCancel={closeMembers}
                destroyOnHidden
                width={880}
            >
                <Space style={{ marginBottom: 12 }} wrap>
                    <Button type="primary" onClick={openCreate}>
                        Tạo tài khoản
                    </Button>
                    <span>Để thêm người đã có tài khoản, hãy nhờ quản trị viên.</span>
                </Space>
                {notice && <Alert type="success" showIcon title={notice} style={{ marginBottom: 12 }} />}
                {memberError && <Alert type="error" showIcon title={memberError} style={{ marginBottom: 12 }} />}
                <Table<Member>
                    rowKey="id"
                    size="small"
                    loading={saving || (members === null && !memberError)}
                    dataSource={members ?? []}
                    pagination={{ pageSize: 10, hideOnSinglePage: true }}
                    scroll={{ x: 'max-content' }}
                    locale={{ emptyText: 'Chưa có thành viên.' }}
                    columns={[
                        {
                            title: 'Thành viên',
                            key: 'member',
                            render: (_, m) => (
                                <Space size="small">
                                    <span>
                                        {m.name} ({m.username})
                                    </span>
                                    {m.locked && <Tag color="red">Đã khóa</Tag>}
                                </Space>
                            ),
                        },
                        {
                            title: 'Vai trò',
                            key: 'role',
                            render: (_, m) =>
                                m.role === 'admin' ? (
                                    'Quản trị drive'
                                ) : (
                                    <Select<GrantableRole>
                                        size="small"
                                        aria-label={`Vai trò của ${m.username}`}
                                        value={m.role}
                                        options={ROLE_OPTIONS}
                                        style={{ minWidth: 120 }}
                                        onChange={(role) =>
                                            void change(
                                                '/api/v1/manager/drives/members/update',
                                                { drive_id: drive?.id, user_id: m.id, role },
                                                `Đã đổi vai trò của "${m.username}".`,
                                            )
                                        }
                                    />
                                ),
                        },
                        {
                            title: 'Thao tác',
                            key: 'actions',
                            render: (_, m) => (
                                <Space size="small">
                                    {m.can_manage && (
                                        <Button
                                            size="small"
                                            aria-label={`Sửa tài khoản ${m.username}`}
                                            onClick={() => openEdit(m)}
                                        >
                                            Sửa
                                        </Button>
                                    )}
                                    {m.can_manage && (
                                        <Popconfirm
                                            title={
                                                m.locked
                                                    ? `Mở khóa "${m.username}"? Người này đăng nhập lại được trên toàn hệ thống.`
                                                    : `Khóa "${m.username}"? Người này bị đăng xuất và không vào được LaraNAS nữa, kể cả tệp riêng và drive khác.`
                                            }
                                            okText={m.locked ? 'Xác nhận mở khóa' : 'Xác nhận khóa'}
                                            cancelText="Hủy"
                                            onConfirm={() =>
                                                void change(
                                                    '/api/v1/manager/accounts/lock',
                                                    { user_id: m.id, locked: !m.locked },
                                                    m.locked
                                                        ? `Đã mở khóa "${m.username}".`
                                                        : `Đã khóa "${m.username}".`,
                                                )
                                            }
                                        >
                                            <Button
                                                size="small"
                                                aria-label={`${m.locked ? 'Mở khóa' : 'Khóa'} tài khoản ${m.username}`}
                                            >
                                                {m.locked ? 'Mở khóa' : 'Khóa'}
                                            </Button>
                                        </Popconfirm>
                                    )}
                                    {m.role !== 'admin' && (
                                        <Popconfirm
                                            title={`Gỡ "${m.username}" khỏi drive? Tệp của drive và tài khoản vẫn giữ nguyên, nhưng bạn không quản lý tài khoản này nữa.`}
                                            okText="Xác nhận gỡ"
                                            cancelText="Hủy"
                                            okButtonProps={{ danger: true }}
                                            onConfirm={() =>
                                                void change(
                                                    '/api/v1/manager/drives/members/delete',
                                                    { drive_id: drive?.id, user_id: m.id },
                                                    `Đã gỡ "${m.username}" khỏi drive.`,
                                                )
                                            }
                                        >
                                            <Button
                                                size="small"
                                                danger
                                                disabled={m.locked}
                                                title={m.locked ? 'Mở khóa tài khoản trước khi gỡ' : undefined}
                                                aria-label={`Gỡ ${m.username}`}
                                            >
                                                Gỡ
                                            </Button>
                                        </Popconfirm>
                                    )}
                                </Space>
                            ),
                        },
                    ]}
                />
            </Modal>

            <Modal
                open={creating}
                title="Tạo tài khoản thành viên"
                okText="Tạo"
                cancelText="Hủy"
                confirmLoading={saving}
                onOk={() => createForm.submit()}
                cancelButtonProps={{ disabled: saving }}
                onCancel={() => !saving && setCreating(false)}
                forceRender
            >
                {creating && formError && (
                    <Alert type="error" showIcon title={formError} style={{ marginBottom: 12 }} />
                )}
                <Form<NewAccount>
                    form={createForm}
                    name="team-create"
                    layout="vertical"
                    requiredMark={false}
                    initialValues={{ role: 'viewer' }}
                    onFinish={(values) => void createAccount(values)}
                >
                    <Form.Item name="name" label="Họ và tên" rules={required('Vui lòng nhập họ và tên')}>
                        <Input autoComplete="off" />
                    </Form.Item>
                    <Form.Item name="username" label="Tài khoản" rules={required('Vui lòng nhập tài khoản')}>
                        <Input autoComplete="off" />
                    </Form.Item>
                    <Form.Item name="password" label="Mật khẩu" rules={required('Vui lòng nhập mật khẩu')}>
                        <Input.Password autoComplete="new-password" />
                    </Form.Item>
                    <Form.Item name="role" label="Vai trò trong drive">
                        <Select options={ROLE_OPTIONS} />
                    </Form.Item>
                </Form>
            </Modal>

            <Modal
                open={editing !== null}
                title={editing ? `Sửa tài khoản "${editing.username}"` : 'Sửa tài khoản'}
                okText="Lưu"
                cancelText="Hủy"
                confirmLoading={saving}
                onOk={() => editForm.submit()}
                cancelButtonProps={{ disabled: saving }}
                onCancel={() => !saving && setEditing(null)}
                forceRender
            >
                {editing && formError && <Alert type="error" showIcon title={formError} style={{ marginBottom: 12 }} />}
                <Form<AccountEdit>
                    form={editForm}
                    name="team-edit"
                    layout="vertical"
                    requiredMark={false}
                    onFinish={(values) => void saveAccount(values)}
                >
                    <Form.Item name="name" label="Họ và tên mới" rules={required('Vui lòng nhập họ và tên')}>
                        <Input autoComplete="off" />
                    </Form.Item>
                    <Form.Item
                        name="password"
                        label="Mật khẩu mới"
                        extra="Để trống để giữ nguyên. Đổi mật khẩu sẽ đăng xuất người này khỏi mọi thiết bị."
                    >
                        <Input.Password autoComplete="new-password" />
                    </Form.Item>
                </Form>
            </Modal>
        </AdminShell>
    );
}
