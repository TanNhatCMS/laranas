import { Link } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';
import { apiPost, convertBytes } from '../../lib/api';
import { formatTime } from '../AreaListing';

/** One entry of `POST /api/v1/dashboard`: either the widget data or the error that widget hit. */
export interface WidgetResult {
    data?: unknown;
    error?: string;
}

interface WidgetDef {
    title: string;
    wide?: boolean;
    render: (data: unknown) => ReactNode;
}

function widget<T>(title: string, render: (data: T) => ReactNode, wide = false): WidgetDef {
    return { title, wide, render: (data) => render(data as T) };
}

export const TYPE_LABEL: Record<string, string> = {
    document: 'Tài liệu',
    image: 'Hình ảnh',
    video: 'Video',
    audio: 'Âm thanh',
    link: 'Liên kết',
    file: 'Khác',
};

const TASK_LABEL: Record<string, string> = {
    'chunks:gc': 'Dọn chunk mồ côi',
    'chunks:reconcile': 'Đối soát chunk',
    'chunks:tier': 'Chuyển chunk sang tầng lạnh',
};

const HEALTH_TONE: Record<string, string> = { ok: 'success', warning: 'warning', skipped: 'warning' };

const percent = (used: number, total: number) =>
    total > 0 ? Math.min(100, Math.round((used / total) * 1000) / 10) : 0;
const fromEpoch = (seconds?: number | null) => (seconds ? new Date(seconds * 1000).toLocaleString('vi-VN') : '—');
const shortDay = (day: string) => day.split('-').reverse().slice(0, 2).join('/');

function Meter({ value, label }: { value: number; label: string }) {
    const level = value >= 90 ? 'danger' : value >= 70 ? 'warning' : undefined;
    return <progress className="meter" value={value} max={100} aria-label={label} data-level={level} />;
}

function Stats({ items }: { items: [string, ReactNode, string?][] }) {
    return (
        <dl className="stat-grid">
            {items.map(([label, value, tone]) => (
                <div key={label} className="stat">
                    <dt>{label}</dt>
                    <dd data-tone={tone}>{value}</dd>
                </div>
            ))}
        </dl>
    );
}

function Rows({ children, empty }: { children: ReactNode[]; empty: string }) {
    return children.length > 0 ? <ul className="list-rows">{children}</ul> : <p className="muted">{empty}</p>;
}

function More({ href, label = 'Xem tất cả' }: { href: string; label?: string }) {
    return (
        <Link href={href} className="widget-more">
            {label}
        </Link>
    );
}

interface Item {
    id: number;
    name?: string | null;
    item_type?: string;
    location?: string | null;
}

function ItemList({ data, href, empty }: { data: { total: number; items: Item[] }; href: string; empty: string }) {
    return (
        <>
            <Rows empty={empty}>
                {data.items.map((item) => (
                    <li key={`${item.item_type}-${item.id}`}>
                        <span>{item.name ?? '(không tên)'}</span>
                        <span className="muted">{item.item_type === 'folder' ? 'Thư mục' : (item.location ?? '')}</span>
                    </li>
                ))}
            </Rows>
            {data.total > data.items.length && <More href={href} label={`Xem tất cả ${data.total}`} />}
        </>
    );
}

function LoginRows({
    items,
}: {
    items: {
        id: string;
        successful?: boolean;
        blocked: boolean;
        ip_address?: string | null;
        username?: string | null;
        observed_at: number;
    }[];
}) {
    return (
        <Rows empty="Chưa có lần đăng nhập nào.">
            {items.map((a) => (
                <li key={a.id}>
                    <span>
                        {a.username !== undefined && <strong>{a.username ?? '—'} </strong>}
                        {a.ip_address !== undefined && (a.ip_address ?? '—')}
                    </span>
                    <span>
                        <span className="badge" data-tone={a.blocked ? 'danger' : a.successful ? 'success' : 'warning'}>
                            {a.blocked ? 'Bị chặn' : a.successful ? 'Thành công' : 'Thất bại'}
                        </span>{' '}
                        <span className="muted">{fromEpoch(a.observed_at)}</span>
                    </span>
                </li>
            ))}
        </Rows>
    );
}

function DayBars({ days, label }: { days: { day: string; count: number }[]; label: string }) {
    const max = Math.max(1, ...days.map((d) => d.count));
    return (
        <div
            className="day-bars"
            role="img"
            aria-label={`${label}: ${days.map((d) => `${shortDay(d.day)} ${d.count}`).join(', ')}`}
        >
            {days.map((d) => (
                <div key={d.day} title={`${shortDay(d.day)}: ${d.count}`}>
                    <span style={{ height: `${(d.count / max) * 100}%` }} />
                    <small>{shortDay(d.day)}</small>
                </div>
            ))}
        </div>
    );
}

interface NotificationItem {
    id: number;
    title: string;
    body?: string | null;
    url?: string | null;
    read_at?: string | null;
    created_at: string;
}

function Notifications({ data }: { data: { unread: number; items: NotificationItem[] } }) {
    const [items, setItems] = useState(data.items);
    const [unread, setUnread] = useState(data.unread);
    const [error, setError] = useState('');

    async function markRead(ids?: number[]) {
        setError('');
        try {
            const res = await apiPost('/api/v1/notifications/read', ids ? { ids } : {});
            if (!res.success) {
                setError(res.message ?? 'Không đánh dấu được.');
                return;
            }
            const now = new Date().toISOString();
            setItems((list) => list.map((n) => (!ids || ids.includes(n.id) ? { ...n, read_at: n.read_at ?? now } : n)));
            setUnread((count) => (ids ? Math.max(0, count - ids.length) : 0));
        } catch (err) {
            setError(err instanceof Error ? err.message : 'Không đánh dấu được.');
        }
    }

    return (
        <>
            <Stats items={[['Chưa đọc', unread, unread > 0 ? 'warning' : undefined]]} />
            {error && (
                <p role="alert" className="notice" data-tone="danger">
                    {error}
                </p>
            )}
            <Rows empty="Không có thông báo nào.">
                {items.map((n) => (
                    <li key={n.id} data-unread={!n.read_at || undefined}>
                        <span>
                            {n.url ? <Link href={n.url}>{n.title}</Link> : <strong>{n.title}</strong>}
                            {n.body && <span className="cell-sub muted">{n.body}</span>}
                        </span>
                        <span>
                            <span className="muted">{formatTime(n.created_at)}</span>
                            {!n.read_at && (
                                <button
                                    type="button"
                                    onClick={() => void markRead([n.id])}
                                    className="btn btn-sm"
                                    aria-label={`Đánh dấu đã đọc: ${n.title}`}
                                >
                                    Đã đọc
                                </button>
                            )}
                        </span>
                    </li>
                ))}
            </Rows>
            {unread > 0 && (
                <button type="button" onClick={() => void markRead()} className="btn btn-sm widget-more">
                    Đánh dấu tất cả đã đọc
                </button>
            )}
        </>
    );
}

/** Renderer for each widget key the server may return. Keys the client does not know are skipped. */
export const WIDGETS: Record<string, WidgetDef> = {
    notifications: widget<{ unread: number; items: NotificationItem[] }>('Thông báo', (d) => (
        <Notifications data={d} />
    )),
    storage: widget<{
        used_bytes: number;
        quota_bytes: number;
        file_count: number;
        by_type: { type: string; count: number }[];
    }>('Dung lượng', (d) => {
        const used = percent(d.used_bytes, d.quota_bytes);
        return (
            <>
                <p>
                    <strong>{convertBytes(d.used_bytes)}</strong>
                    <span className="muted">
                        {' '}
                        / {d.quota_bytes > 0 ? convertBytes(d.quota_bytes) : 'không giới hạn'}
                    </span>
                </p>
                {d.quota_bytes > 0 && <Meter value={used} label={`Đã dùng ${used}%`} />}
                {used >= 90 && (
                    <p className="notice" data-tone="warning">
                        Dung lượng sắp đầy
                    </p>
                )}
                <Rows empty="Chưa có tệp nào.">
                    {d.by_type.map((t) => (
                        <li key={t.type}>
                            <span>{TYPE_LABEL[t.type] ?? t.type}</span>
                            <span className="num">{t.count}</span>
                        </li>
                    ))}
                </Rows>
            </>
        );
    }),
    recent: widget<{ total: number; items: Item[] }>('Gần đây', (d) => (
        <ItemList data={d} href="/recent" empty="Chưa có mục nào." />
    )),
    starred: widget<{ total: number; items: Item[] }>('Đã gắn sao', (d) => (
        <ItemList data={d} href="/starred" empty="Chưa gắn sao mục nào." />
    )),
    shared_with_me: widget<{ total: number; items: Item[] }>('Được chia sẻ với tôi', (d) => (
        <ItemList data={d} href="/shared-with-me" empty="Chưa có mục nào được chia sẻ." />
    )),
    share_links: widget<{
        active: number;
        items: {
            id: number;
            item_name?: string | null;
            role: string;
            revoked_at?: string | null;
            expires_at?: string | null;
        }[];
    }>('Liên kết chia sẻ của tôi', (d) => (
        <>
            <Stats items={[['Đang mở', d.active, 'success']]} />
            <Rows empty="Chưa tạo liên kết nào.">
                {d.items.map((l) => (
                    <li key={l.id}>
                        <span>{l.item_name ?? '(đã xóa)'}</span>
                        <span className="muted">
                            {l.revoked_at
                                ? 'Đã thu hồi'
                                : l.expires_at
                                  ? `Hết hạn ${formatTime(l.expires_at)}`
                                  : l.role}
                        </span>
                    </li>
                ))}
            </Rows>
            <More href="/share-links" />
        </>
    )),
    trash_expiring: widget<{ total: number; items: { id: number; name?: string | null; days_remaining: number }[] }>(
        'Thùng rác sắp xóa vĩnh viễn',
        (d) => (
            <>
                <Rows empty="Không có tệp nào sắp bị xóa.">
                    {d.items.map((f) => (
                        <li key={f.id}>
                            <span>{f.name ?? '(không tên)'}</span>
                            <span className="badge" data-tone={f.days_remaining <= 2 ? 'danger' : 'warning'}>
                                còn {f.days_remaining} ngày
                            </span>
                        </li>
                    ))}
                </Rows>
                {d.total > 0 && <More href="/my-drive?view=trash" label={`Mở thùng rác (${d.total})`} />}
            </>
        ),
    ),
    logins: widget<{ successful_30d: number; failed_30d: number; items: Parameters<typeof LoginRows>[0]['items'] }>(
        'Lịch sử đăng nhập của tôi',
        (d) => (
            <>
                <Stats
                    items={[
                        ['Thành công (30 ngày)', d.successful_30d],
                        ['Thất bại (30 ngày)', d.failed_30d, d.failed_30d > 0 ? 'warning' : undefined],
                    ]}
                />
                <LoginRows items={d.items} />
                <More href="/security/logins" />
            </>
        ),
    ),
    activity: widget<{
        scope: string;
        items: {
            id: number;
            action: string;
            subject_type?: string | null;
            causer?: { name?: string | null } | null;
            created_at: string;
        }[];
    }>(
        'Hoạt động gần đây',
        (d) => (
            <Rows empty="Chưa có hoạt động nào.">
                {d.items.map((a) => (
                    <li key={a.id}>
                        <span>
                            {d.scope !== 'own' && <strong>{a.causer?.name ?? 'Khách'} </strong>}
                            {a.action}
                            {a.subject_type && (
                                <span className="muted"> · {a.subject_type === 'folder' ? 'thư mục' : 'tệp'}</span>
                            )}
                        </span>
                        <span className="muted">{formatTime(a.created_at)}</span>
                    </li>
                ))}
            </Rows>
        ),
        true,
    ),

    team_kpis: widget<{ members: number; folders: number; files: number; used_bytes: number }>('Chỉ số nhóm', (d) => (
        <Stats
            items={[
                ['Thành viên', d.members],
                ['Thư mục', d.folders],
                ['Tệp', d.files],
                ['Dung lượng', convertBytes(d.used_bytes)],
            ]}
        />
    )),
    top_items: widget<{
        files: { id: number; name?: string | null; bytes: number }[];
        folders: { id: number; name: string; bytes: number }[];
    }>(
        'Tệp và thư mục lớn nhất',
        (d) => (
            <div className="widget-columns">
                <section aria-label="Tệp lớn nhất">
                    <p className="eyebrow">Tệp</p>
                    <Rows empty="Chưa có tệp nào.">
                        {d.files.map((f) => (
                            <li key={f.id}>
                                <span>{f.name ?? '(không tên)'}</span>
                                <span className="num">{convertBytes(f.bytes)}</span>
                            </li>
                        ))}
                    </Rows>
                </section>
                <section aria-label="Thư mục lớn nhất">
                    <p className="eyebrow">Thư mục</p>
                    <Rows empty="Chưa có thư mục nào.">
                        {d.folders.map((f) => (
                            <li key={f.id}>
                                <span>{f.name}</span>
                                <span className="num">{convertBytes(f.bytes)}</span>
                            </li>
                        ))}
                    </Rows>
                </section>
            </div>
        ),
        true,
    ),
    team: widget<{
        share_links: { active: number; revoked: number; expired: number };
        uploads_7d: { day: string; count: number }[];
        top_uploaders: { id: number; name: string; username: string; files: number }[];
    }>(
        'Hoạt động của nhóm',
        (d) => (
            <>
                <Stats
                    items={[
                        ['Liên kết đang mở', d.share_links.active, 'success'],
                        ['Hết hạn', d.share_links.expired, d.share_links.expired > 0 ? 'warning' : undefined],
                        ['Đã thu hồi', d.share_links.revoked],
                    ]}
                />
                <p className="eyebrow">Tải lên 7 ngày</p>
                <DayBars days={d.uploads_7d} label="Tệp tải lên theo ngày" />
                <p className="eyebrow">Tải lên nhiều nhất (30 ngày)</p>
                <Rows empty="Chưa có tệp tải lên.">
                    {d.top_uploaders.map((u) => (
                        <li key={u.id}>
                            <span>
                                {u.name} <span className="muted">@{u.username}</span>
                            </span>
                            <span className="num">{u.files}</span>
                        </li>
                    ))}
                </Rows>
                <More href="/manager/share-links" label="Liên kết chia sẻ toàn nhóm" />
            </>
        ),
        true,
    ),
    failed_logins: widget<{ items: Parameters<typeof LoginRows>[0]['items'] }>('Đăng nhập thất bại (7 ngày)', (d) => (
        <>
            <LoginRows items={d.items} />
            <More href="/manager/login-attempts" />
        </>
    )),
    file_requests: widget<{ open: number; items: { id: number; folder_name: string; expires_at?: string | null }[] }>(
        'Yêu cầu tệp đang mở',
        (d) => (
            <>
                <Stats items={[['Đang mở', d.open]]} />
                <Rows empty="Không có yêu cầu nào đang mở.">
                    {d.items.map((r) => (
                        <li key={r.id}>
                            <span>{r.folder_name}</span>
                            <span className="muted">
                                {r.expires_at ? `Hết hạn ${formatTime(r.expires_at)}` : 'Không hết hạn'}
                            </span>
                        </li>
                    ))}
                </Rows>
            </>
        ),
    ),

    health: widget<{
        finished_at: number | null;
        checks: { name: string; label: string; status: string; short_summary: string }[];
    }>('Sức khỏe hệ thống', (d) => (
        <>
            <p className="muted">Lần kiểm tra gần nhất: {fromEpoch(d.finished_at)}</p>
            <Rows empty="Chưa có kết quả kiểm tra nào.">
                {d.checks.map((c) => (
                    <li key={c.name}>
                        <span>{c.label}</span>
                        <span className="badge" data-tone={HEALTH_TONE[c.status] ?? 'danger'}>
                            {c.short_summary || c.status}
                        </span>
                    </li>
                ))}
            </Rows>
            <More href="/admin/health" />
        </>
    )),
    disks: widget<{
        items: {
            id: number;
            name: string;
            tier: string;
            health_status: string;
            quota_bytes: number | null;
            usage: { total: number | null; free: number | null; used: number } | null;
        }[];
    }>('Ổ đĩa', (d) => (
        <>
            <Rows empty="Chưa có ổ đĩa nào.">
                {d.items.map((disk) => {
                    const total = disk.quota_bytes ?? disk.usage?.total ?? 0;
                    const used = disk.usage?.used ?? 0;
                    return (
                        <li key={disk.id} className="disk-row">
                            <span>
                                {disk.name}{' '}
                                <span className="badge" data-tone={disk.tier === 'cold' ? 'violet' : 'info'}>
                                    {disk.tier === 'cold' ? 'Lạnh' : 'Nóng'}
                                </span>{' '}
                                {disk.health_status !== 'online' && (
                                    <span className="badge" data-tone="danger">
                                        {disk.health_status}
                                    </span>
                                )}
                            </span>
                            <span className="num">
                                {disk.usage
                                    ? `${convertBytes(used)}${total > 0 ? ` / ${convertBytes(total)}` : ''}`
                                    : 'Không đọc được'}
                            </span>
                            {total > 0 && (
                                <Meter value={percent(used, total)} label={`${disk.name}: ${percent(used, total)}%`} />
                            )}
                        </li>
                    );
                })}
            </Rows>
            <More href="/admin/disks" />
        </>
    )),
    users: widget<{ total: number; active_30d: number; by_role: { admin: number; manager: number; member: number } }>(
        'Người dùng',
        (d) => (
            <>
                <Stats
                    items={[
                        ['Tổng số', d.total],
                        ['Hoạt động (30 ngày)', d.active_30d],
                        ['Quản trị viên', d.by_role.admin],
                        ['Quản lý', d.by_role.manager],
                        ['Thành viên', d.by_role.member],
                    ]}
                />
                <More href="/admin/users" />
            </>
        ),
    ),
    security: widget<{ failed_24h: number; failed_7d: number; blocked_7d: number }>('Bảo mật', (d) => (
        <>
            <Stats
                items={[
                    ['Thất bại (24 giờ)', d.failed_24h, d.failed_24h > 0 ? 'warning' : undefined],
                    ['Thất bại (7 ngày)', d.failed_7d],
                    ['Bị chặn (7 ngày)', d.blocked_7d, d.blocked_7d > 0 ? 'danger' : undefined],
                ]}
            />
            <More href="/admin/login-attempts" />
        </>
    )),
    queue: widget<{ connection: string; pending: number; failed: number }>('Hàng đợi', (d) => (
        <>
            <Stats
                items={[
                    ['Đang chờ', d.pending],
                    ['Lỗi', d.failed, d.failed > 0 ? 'danger' : undefined],
                ]}
            />
            {d.connection !== 'database' && (
                <p className="form-hint">Kết nối {d.connection}: số job đang chờ chỉ đếm được với kết nối database.</p>
            )}
        </>
    )),
    maintenance: widget<{
        runs: Record<string, { succeeded: boolean; error?: string | null; finished_at: string } | null>;
        thumbnails_missing: number;
    }>('Bảo trì dữ liệu', (d) => (
        <>
            <Rows empty="">
                {Object.entries(d.runs).map(([task, run]) => (
                    <li key={task}>
                        <span>{TASK_LABEL[task] ?? task}</span>
                        {run ? (
                            <span title={run.error ?? undefined}>
                                <span className="badge" data-tone={run.succeeded ? 'success' : 'danger'}>
                                    {run.succeeded ? 'Thành công' : 'Lỗi'}
                                </span>{' '}
                                <span className="muted">{formatTime(run.finished_at)}</span>
                            </span>
                        ) : (
                            <span className="muted">Chưa chạy</span>
                        )}
                    </li>
                ))}
            </Rows>
            <Stats
                items={[
                    ['Thumbnail còn thiếu', d.thumbnails_missing, d.thumbnails_missing > 0 ? 'warning' : undefined],
                ]}
            />
        </>
    )),
};
