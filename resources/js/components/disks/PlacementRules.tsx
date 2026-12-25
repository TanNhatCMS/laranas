import { Button, Radio, Select } from 'antd';
import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';
import type { Folder, PlacementRule, StorageDisk } from '../../types/models';

interface PlacementRulesProps {
    disks: StorageDisk[];
}

interface SharedDriveOption {
    id: number;
    name: string;
}

type TargetKind = 'folder' | 'shared_drive';

interface RuleForm {
    /** Rule dang sua (API khong co update: sua = xoa roi tao lai). */
    editingId: number | null;
    kind: TargetKind;
    folderId: string;
    driveId: string;
    diskId: string;
}

const EMPTY_FORM: RuleForm = { editingId: null, kind: 'folder', folderId: '', driveId: '', diskId: '' };

const HTTP_MESSAGES: Record<string, string> = {
    'HTTP 400': 'Dữ liệu không hợp lệ.',
    'HTTP 404': 'Không tìm thấy đối tượng.',
    'HTTP 409': 'Quy tắc đặt tệp đã tồn tại cho đối tượng này.',
};

function errorText(err: unknown, fallback: string): string {
    if (err instanceof Error) return HTTP_MESSAGES[err.message] ?? err.message;
    return fallback;
}

export default function PlacementRules({ disks }: PlacementRulesProps) {
    const [rules, setRules] = useState<PlacementRule[]>([]);
    const [rootFolders, setRootFolders] = useState<Folder[]>([]);
    const [drives, setDrives] = useState<SharedDriveOption[]>([]);
    const [form, setForm] = useState<RuleForm | null>(null);
    const [error, setError] = useState('');
    const [message, setMessage] = useState('');
    const [busy, setBusy] = useState(false);

    const loadRules = useCallback(async () => {
        try {
            const res = await apiPost<{ placement_rules: PlacementRule[] }>('/api/v1/admin/placement-rules');
            if (res.success) setRules(res.data?.placement_rules ?? []);
            else setError(res.message ?? 'Không tải được quy tắc đặt tệp.');
        } catch (err) {
            setError(errorText(err, 'Không tải được quy tắc đặt tệp.'));
        }
    }, []);

    useEffect(() => {
        void loadRules();
        void (async () => {
            try {
                const res = await apiPost<Folder[]>('/api/v1/admin/folder/home');
                if (res.success) setRootFolders(res.data ?? []);
                const drv = await apiPost<{ shared_drives: SharedDriveOption[] }>('/api/v1/admin/shared-drives/list');
                if (drv.success) setDrives(drv.data?.shared_drives ?? []);
            } catch (err) {
                setError(errorText(err, 'Không tải được danh sách thư mục gốc hoặc Shared Drive.'));
            }
        })();
    }, [loadRules]);

    const diskName = (id: number) => disks.find((d) => d.id === id)?.name ?? `#${id}`;

    function targetLabel(rule: PlacementRule): string {
        if (rule.folder_id !== null) {
            const folder = rootFolders.find((f) => f.id === rule.folder_id);
            return `Thư mục gốc: ${folder?.name ?? `#${rule.folder_id}`}`;
        }
        const drive = drives.find((d) => d.id === rule.shared_drive_id);
        return `Shared Drive: ${drive?.name ?? `#${rule.shared_drive_id}`}`;
    }

    function targetBody(kind: TargetKind, folderId: string, driveId: string, diskId: string) {
        return kind === 'folder'
            ? { folder_id: Number(folderId), disk_id: Number(diskId) }
            : { shared_drive_id: Number(driveId), disk_id: Number(diskId) };
    }

    async function create(body: Record<string, unknown>): Promise<boolean> {
        const res = await apiPost('/api/v1/admin/placement-rules/create', body);
        if (res.success) return true;
        setError(res.message ?? 'Không tạo được quy tắc đặt tệp.');
        return false;
    }

    async function submit(event: React.FormEvent) {
        event.preventDefault();
        if (!form) return;
        if (!form.diskId || !(form.kind === 'folder' ? form.folderId : form.driveId)) {
            setError('Hãy chọn đối tượng áp dụng và ổ đĩa đích.');
            return;
        }
        setError('');
        setMessage('');
        setBusy(true);
        try {
            const body = targetBody(form.kind, form.folderId, form.driveId, form.diskId);
            if (form.editingId !== null) {
                const old = rules.find((r) => r.id === form.editingId);
                const del = await apiPost('/api/v1/admin/placement-rules/delete', { id: form.editingId });
                if (!del.success) {
                    setError(del.message ?? 'Không cập nhật được quy tắc đặt tệp.');
                    return;
                }
                if (!(await create(body))) {
                    if (old) {
                        await apiPost('/api/v1/admin/placement-rules/create', {
                            disk_id: old.disk_id,
                            ...(old.folder_id !== null
                                ? { folder_id: old.folder_id }
                                : { shared_drive_id: old.shared_drive_id }),
                        }).catch(() => null);
                    }
                    await loadRules();
                    return;
                }
                setMessage('Đã cập nhật quy tắc đặt tệp.');
            } else {
                if (!(await create(body))) return;
                setMessage('Đã tạo quy tắc đặt tệp.');
            }
            setForm(null);
            await loadRules();
        } catch (err) {
            setError(errorText(err, 'Không lưu được quy tắc đặt tệp.'));
            await loadRules();
        } finally {
            setBusy(false);
        }
    }

    async function remove(rule: PlacementRule) {
        if (!window.confirm('Xóa quy tắc đặt tệp này?')) return;
        setError('');
        setMessage('');
        try {
            const res = await apiPost('/api/v1/admin/placement-rules/delete', { id: rule.id });
            if (res.success) {
                setMessage(res.message ?? 'Đã xóa quy tắc đặt tệp.');
                await loadRules();
            } else {
                setError(res.message ?? 'Không xóa được quy tắc đặt tệp.');
            }
        } catch (err) {
            setError(errorText(err, 'Không xóa được quy tắc đặt tệp.'));
        }
    }

    function startEdit(rule: PlacementRule) {
        setForm({
            editingId: rule.id,
            kind: rule.folder_id !== null ? 'folder' : 'shared_drive',
            folderId: rule.folder_id !== null ? String(rule.folder_id) : '',
            driveId: rule.shared_drive_id !== null ? String(rule.shared_drive_id) : '',
            diskId: String(rule.disk_id),
        });
    }

    const set = <K extends keyof RuleForm>(key: K, value: RuleForm[K]) =>
        setForm((prev) => (prev ? { ...prev, [key]: value } : prev));

    return (
        <section className="mt-8">
            <div className="mb-3 flex items-center justify-between">
                <h2 className="text-lg font-semibold">Quy tắc đặt tệp</h2>
                <Button type="primary" onClick={() => setForm({ ...EMPTY_FORM })}>
                    Thêm quy tắc
                </Button>
            </div>
            {message && <p className="mb-3 rounded bg-green-50 px-3 py-2 text-sm text-green-700">{message}</p>}
            {error && (
                <p role="alert" className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">
                    {error}
                </p>
            )}

            {form && (
                <form onSubmit={submit} className="mb-4 space-y-3 rounded-lg border border-gray-200 bg-white p-4">
                    <h3 className="font-semibold">
                        {form.editingId === null ? 'Thêm quy tắc' : `Sửa quy tắc #${form.editingId}`}
                    </h3>
                    <fieldset className="flex gap-4 text-sm">
                        <legend className="mb-1 text-xs text-gray-500">Áp dụng cho</legend>
                        <Radio
                            name="placement-target"
                            checked={form.kind === 'folder'}
                            onChange={() => set('kind', 'folder')}
                        >
                            Thư mục gốc
                        </Radio>
                        <Radio
                            name="placement-target"
                            checked={form.kind === 'shared_drive'}
                            onChange={() => set('kind', 'shared_drive')}
                        >
                            Shared Drive
                        </Radio>
                    </fieldset>
                    {form.kind === 'folder' ? (
                        <Select
                            aria-label="Thư mục gốc"
                            value={form.folderId}
                            onChange={(value: string) => set('folderId', value)}
                            style={{ minWidth: 160 }}
                        >
                            <Select.Option value="">Chọn thư mục gốc</Select.Option>
                            {rootFolders.map((f) => (
                                <Select.Option key={f.id} value={String(f.id)}>
                                    {f.name}
                                </Select.Option>
                            ))}
                        </Select>
                    ) : (
                        <Select
                            aria-label="Shared Drive"
                            value={form.driveId}
                            onChange={(value: string) => set('driveId', value)}
                            style={{ minWidth: 160 }}
                        >
                            <Select.Option value="">Chọn Shared Drive</Select.Option>
                            {drives.map((d) => (
                                <Select.Option key={d.id} value={String(d.id)}>
                                    {d.name}
                                </Select.Option>
                            ))}
                        </Select>
                    )}
                    <Select
                        aria-label="Ổ đĩa đích"
                        value={form.diskId}
                        onChange={(value: string) => set('diskId', value)}
                        style={{ minWidth: 160 }}
                    >
                        <Select.Option value="">Chọn ổ đĩa đích</Select.Option>
                        {disks.map((d) => (
                            <Select.Option key={d.id} value={String(d.id)}>
                                {d.name}
                            </Select.Option>
                        ))}
                    </Select>
                    <div className="flex gap-2">
                        <Button
                            type="primary"
                            htmlType="submit"
                            disabled={busy || !form.diskId || !(form.kind === 'folder' ? form.folderId : form.driveId)}
                        >
                            Lưu
                        </Button>
                        <Button onClick={() => setForm(null)}>Hủy</Button>
                    </div>
                </form>
            )}

            {rules.length === 0 ? (
                <p className="text-sm text-gray-500">Chưa có quy tắc nào. Tệp mới được lưu vào ổ đĩa mặc định.</p>
            ) : (
                <ul className="space-y-2">
                    {rules.map((rule) => (
                        <li
                            key={rule.id}
                            className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-gray-200 bg-white px-4 py-2 text-sm"
                        >
                            <span>
                                {targetLabel(rule)} → <strong>{diskName(rule.disk_id)}</strong>
                            </span>
                            <span className="flex gap-3">
                                <Button type="link" onClick={() => startEdit(rule)}>
                                    Sửa
                                </Button>
                                <Button type="link" danger onClick={() => void remove(rule)}>
                                    Xóa
                                </Button>
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
