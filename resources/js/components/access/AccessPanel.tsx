import { useCallback, useEffect, useState } from 'react';
import { apiPost } from '../../lib/api';
import { expiryToIso, isoToInput } from '../../lib/expiry';

export type Relation = 'viewer' | 'editor' | 'admin';

interface Person {
    id: number;
    name: string;
    username: string;
}

interface AccessMember {
    user: Person;
    relation: Relation;
    direct: { relation: Relation; expires_at: string | null } | null;
    /** `folder_name` is null when the viewer cannot open that parent folder. */
    inherited: { folder_id: number | null; folder_name: string | null; relation: Relation } | null;
    can_change: boolean;
}

/** `POST /api/v1/access/show`, also the answer of every change. */
interface AccessOverview {
    owner: Person | null;
    restricted: boolean;
    can_restrict: boolean;
    can_add: boolean;
    notice: string | null;
    members: AccessMember[];
}

const RELATIONS: Relation[] = ['viewer', 'editor', 'admin'];
export const RELATION_LABELS: Record<Relation, string> = {
    viewer: 'Người xem',
    editor: 'Người chỉnh sửa',
    admin: 'Quản trị',
};
const LOAD_ERROR = 'Không tải được danh sách người có quyền.';
const SAVE_ERROR = 'Không lưu được thay đổi.';
const FIELD = 'rounded-md border border-gray-300 px-2 py-1 text-sm';

function sourceText(member: AccessMember): string {
    if (!member.inherited) return '';
    const from = member.inherited.folder_name ? `“${member.inherited.folder_name}”` : 'thư mục cha';
    return `${RELATION_LABELS[member.inherited.relation]} kế thừa từ ${from}`;
}

/** Ai vào được một thư mục hoặc tệp, với quyền gì, tới khi nào; và chia sẻ cho người khác. */
export default function AccessPanel({
    type,
    id,
    onChanged,
}: {
    type: 'folder' | 'file';
    id: number;
    onChanged?: () => void;
}) {
    const [access, setAccess] = useState<AccessOverview | null>(null);
    const [error, setError] = useState('');
    const [busy, setBusy] = useState(false);
    const [query, setQuery] = useState('');
    const [found, setFound] = useState<Person[]>([]);
    const [picked, setPicked] = useState<Person | null>(null);
    const [relation, setRelation] = useState<Relation>('viewer');
    const [expiry, setExpiry] = useState('');

    const levels = type === 'file' ? RELATIONS.filter((r) => r !== 'admin') : RELATIONS;

    const send = useCallback(
        async (action: string, body: Record<string, unknown>, failure: string) => {
            setError('');
            setBusy(true);
            try {
                const res = await apiPost<AccessOverview>(`/api/v1/access/${action}`, {
                    shareable_type: type,
                    shareable_id: id,
                    ...body,
                });
                if (res.success && res.data) {
                    setAccess(res.data);
                    return true;
                }
                setError(res.message ?? failure);
            } catch (err) {
                setError(err instanceof Error ? err.message : failure);
            } finally {
                setBusy(false);
            }
            return false;
        },
        [type, id],
    );

    useEffect(() => {
        setAccess(null);
        void send('show', {}, LOAD_ERROR);
    }, [send]);

    useEffect(() => {
        const q = query.trim();
        if (!q || picked) {
            setFound([]);
            return;
        }
        let cancelled = false;
        const timer = setTimeout(() => {
            apiPost<{ users: Person[] }>('/api/v1/access/candidates', { shareable_type: type, shareable_id: id, q })
                .then((res) => {
                    if (!cancelled) setFound(res.data?.users ?? []);
                })
                .catch(() => {
                    if (!cancelled) setFound([]);
                });
        }, 200);
        return () => {
            cancelled = true;
            clearTimeout(timer);
        };
    }, [query, picked, type, id]);

    async function change(action: string, body: Record<string, unknown>) {
        const done = await send(action, body, SAVE_ERROR);
        if (done) onChanged?.();
        return done;
    }

    async function add(event: React.FormEvent) {
        event.preventDefault();
        if (!picked) return;
        if (await change('grant', { user_id: picked.id, relation, expires_at: expiryToIso(expiry) })) {
            setPicked(null);
            setQuery('');
            setExpiry('');
        }
    }

    const members = access?.members ?? [];

    return (
        <section aria-label="Người có quyền truy cập" className="text-sm">
            <h3 className="mb-1 font-semibold">Người có quyền truy cập</h3>
            {error && (
                <p role="alert" className="mb-2 rounded bg-red-50 px-3 py-2 text-red-700">
                    {error}
                </p>
            )}
            {access?.notice && <p className="mb-2 rounded bg-amber-50 px-3 py-2 text-amber-800">{access.notice}</p>}

            {access?.can_add && (
                <form onSubmit={(event) => void add(event)} className="mb-3 flex flex-wrap items-end gap-2">
                    <label className="flex flex-col">
                        Thêm người
                        <input
                            type="search"
                            value={picked ? `${picked.name} (${picked.username})` : query}
                            placeholder="Tên hoặc tài khoản"
                            autoComplete="off"
                            onChange={(event) => {
                                setPicked(null);
                                setQuery(event.target.value);
                            }}
                            className={FIELD}
                        />
                    </label>
                    <label className="flex flex-col">
                        Quyền được cấp
                        <select
                            value={relation}
                            onChange={(event) => setRelation(event.target.value as Relation)}
                            className={FIELD}
                        >
                            {levels.map((level) => (
                                <option key={level} value={level}>
                                    {RELATION_LABELS[level]}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="flex flex-col">
                        Có quyền đến
                        <input
                            type="datetime-local"
                            value={expiry}
                            onChange={(event) => setExpiry(event.target.value)}
                            className={FIELD}
                        />
                    </label>
                    <button
                        type="submit"
                        disabled={!picked || busy}
                        className="rounded-md bg-blue-600 px-3 py-1.5 font-medium text-white disabled:opacity-50"
                    >
                        Chia sẻ
                    </button>
                    {found.length > 0 && (
                        <ul aria-label="Người tìm thấy" className="w-full rounded-md border border-gray-200">
                            {found.map((person) => (
                                <li key={person.id}>
                                    <button
                                        type="button"
                                        onClick={() => setPicked(person)}
                                        className="w-full px-3 py-1.5 text-left hover:bg-gray-100"
                                    >
                                        {person.name} ({person.username})
                                    </button>
                                </li>
                            ))}
                        </ul>
                    )}
                </form>
            )}

            {access?.owner && (
                <p className="text-gray-600">
                    Chủ sở hữu: {access.owner.name} ({access.owner.username})
                </p>
            )}
            {access && members.length === 0 && <p className="text-gray-500">Chưa chia sẻ cho ai.</p>}
            <ul className="divide-y divide-gray-200" aria-label="Danh sách người có quyền">
                {members.map((member) => (
                    <MemberRow
                        key={member.user.id}
                        member={member}
                        levels={levels}
                        disabled={busy}
                        onGrant={(next, expiresAt) =>
                            void change('grant', { user_id: member.user.id, relation: next, expires_at: expiresAt })
                        }
                        onRevoke={() => {
                            if (window.confirm(`Gỡ quyền của ${member.user.name}?`)) {
                                void change('revoke', { user_id: member.user.id });
                            }
                        }}
                    />
                ))}
            </ul>

            {access?.can_restrict && (
                <label className="mt-3 flex items-start gap-2">
                    <input
                        type="checkbox"
                        checked={access.restricted}
                        disabled={busy}
                        onChange={(event) => void change('restrict', { restricted: event.target.checked })}
                        className="mt-1"
                    />
                    <span>
                        Giới hạn truy cập
                        <span className="block text-xs text-gray-600">
                            Không nhận quyền từ thư mục cha: chỉ những người được chia sẻ riêng ở đây và quản trị của
                            thư mục cha vào được.
                        </span>
                    </span>
                </label>
            )}
        </section>
    );
}

function MemberRow({
    member,
    levels,
    disabled,
    onGrant,
    onRevoke,
}: {
    member: AccessMember;
    levels: Relation[];
    disabled: boolean;
    onGrant: (relation: Relation, expiresAt: string | null) => void;
    onRevoke: () => void;
}) {
    const { user, direct, inherited, relation } = member;
    const saved = isoToInput(direct?.expires_at);
    const [expiry, setExpiry] = useState(saved);
    useEffect(() => setExpiry(saved), [saved]);

    // Quyền cấp riêng chỉ có nghĩa khi mạnh hơn quyền kế thừa.
    const floor = inherited ? RELATIONS.indexOf(inherited.relation) : -1;
    const options = RELATIONS.filter(
        (level) => level === relation || (levels.includes(level) && RELATIONS.indexOf(level) > floor),
    );

    return (
        <li className="flex flex-wrap items-center justify-between gap-2 py-1.5">
            <span>
                {user.name} <span className="text-gray-500">({user.username})</span>
                {inherited && <span className="block text-xs text-gray-600">{sourceText(member)}</span>}
            </span>
            {member.can_change ? (
                <span className="flex flex-wrap items-center gap-2">
                    <select
                        aria-label={`Đổi quyền ${user.name}`}
                        value={relation}
                        disabled={disabled}
                        onChange={(event) => onGrant(event.target.value as Relation, direct?.expires_at ?? null)}
                        className={FIELD}
                    >
                        {options.map((level) => (
                            <option key={level} value={level}>
                                {RELATION_LABELS[level]}
                            </option>
                        ))}
                    </select>
                    {direct && (
                        <>
                            <input
                                type="datetime-local"
                                aria-label={`Hạn của ${user.name}`}
                                title="Để trống là không có hạn"
                                value={expiry}
                                disabled={disabled}
                                onChange={(event) => setExpiry(event.target.value)}
                                onBlur={() => {
                                    if (expiry !== saved) onGrant(direct.relation, expiryToIso(expiry));
                                }}
                                className={FIELD}
                            />
                            <button
                                type="button"
                                disabled={disabled}
                                onClick={onRevoke}
                                className="text-xs text-red-600 disabled:opacity-50"
                            >
                                Gỡ
                            </button>
                        </>
                    )}
                </span>
            ) : (
                <span className="text-gray-600">{RELATION_LABELS[relation]}</span>
            )}
        </li>
    );
}
