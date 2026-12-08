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

const inputCls = 'w-full rounded-md border border-gray-300 px-3 py-2 text-sm';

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
                <button
                    type="button"
                    onClick={() => setForm({ ...EMPTY_FORM })}
                    className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white"
                >
                    Thêm quy tắc
                </button>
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
                        <label className="flex items-center gap-2">
                            <input
                                type="radio"
                                name="placement-target"
                                checked={form.kind === 'folder'}
                                onChange={() => set('kind', 'folder')}
                            />
                            Thư mục gốc
                        </label>
                        <label className="flex items-center gap-2">
                            <input
                                type="radio"
                                name="placement-target"
                                checked={form.kind === 'shared_drive'}
                                onChange={() => set('kind', 'shared_drive')}
                            />
                            Shared Drive
                        </label>
                    </fieldset>
                    {form.kind === 'folder' ? (
                        <select
                            aria-label="Thư mục gốc"
                            value={form.folderId}
                            onChange={(e) => set('folderId', e.target.value)}
                            required
                            className={inputCls}
                        >
                            <option value="">Chọn thư mục gốc</option>
                            {rootFolders.map((f) => (
                                <option key={f.id} value={f.id}>
                                    {f.name}
                                </option>
                            ))}
                        </select>
                    ) : (
                        <select
                            aria-label="Shared Drive"
                            value={form.driveId}
                            onChange={(e) => set('driveId', e.target.value)}
                            required
                            className={inputCls}
                        >
                            <option value="">Chọn Shared Drive</option>
                            {drives.map((d) => (
                                <option key={d.id} value={d.id}>
                                    {d.name}
                                </option>
                            ))}
                        </select>
                    )}
                    <select
                        aria-label="Ổ đĩa đích"
                        value={form.diskId}
                        onChange={(e) => set('diskId', e.target.value)}
                        required
                        className={inputCls}
                    >
                        <option value="">Chọn ổ đĩa đích</option>
                        {disks.map((d) => (
                            <option key={d.id} value={d.id}>
                                {d.name}
                            </option>
                        ))}
                    </select>
                    <div className="flex gap-2">
                        <button
                            type="submit"
                            disabled={busy}
                            className="rounded-md bg-blue-600 px-3 py-1.5 text-sm font-medium text-white disabled:opacity-50"
                        >
                            Lưu
                        </button>
                        <button
                            type="button"
                            onClick={() => setForm(null)}
                            className="rounded-md bg-gray-200 px-3 py-1.5 text-sm"
                        >
                            Hủy
                        </button>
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
                                <button
                                    type="button"
                                    onClick={() => startEdit(rule)}
                                    className="text-gray-600 hover:underline"
                                >
                                    Sửa
                                </button>
                                <button
                                    type="button"
                                    onClick={() => void remove(rule)}
                                    className="text-red-600 hover:underline"
                                >
                                    Xóa
                                </button>
                            </span>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
