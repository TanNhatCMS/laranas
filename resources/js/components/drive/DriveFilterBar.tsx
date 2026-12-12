import {
    CloseOutlined,
    DownOutlined,
    FileExcelOutlined,
    FileImageOutlined,
    FileOutlined,
    FilePdfOutlined,
    FilePptOutlined,
    FileTextOutlined,
    FileZipOutlined,
    FolderFilled,
    LinkOutlined,
    SoundOutlined,
    VideoCameraOutlined,
} from '@ant-design/icons';
import { Button, Dropdown, Input, Popover } from 'antd';
import type { MenuProps } from 'antd';
import { useState, type ReactNode } from 'react';
import type { BrowserFilters } from '../../lib/browser/types-admission';

/**
 * The Loại menu. `folder` and the stored file types go straight to the search API; spreadsheet,
 * presentation, pdf and archive are recognised there by file extension.
 */
export const TYPE_OPTIONS: { value: string; label: string; icon: ReactNode; color: string }[] = [
    { value: 'folder', label: 'Thư mục', icon: <FolderFilled />, color: '#5f6368' },
    { value: 'document', label: 'Tài liệu', icon: <FileTextOutlined />, color: '#4285f4' },
    { value: 'spreadsheet', label: 'Bảng tính', icon: <FileExcelOutlined />, color: '#0f9d58' },
    { value: 'presentation', label: 'Bản trình bày', icon: <FilePptOutlined />, color: '#f4b400' },
    { value: 'pdf', label: 'PDF', icon: <FilePdfOutlined />, color: '#ea4335' },
    { value: 'image', label: 'Ảnh và hình ảnh', icon: <FileImageOutlined />, color: '#ea4335' },
    { value: 'video', label: 'Video', icon: <VideoCameraOutlined />, color: '#ea4335' },
    { value: 'audio', label: 'Âm thanh', icon: <SoundOutlined />, color: '#ea4335' },
    { value: 'archive', label: 'Tệp lưu trữ (zip)', icon: <FileZipOutlined />, color: '#5f6368' },
    { value: 'link', label: 'Liên kết', icon: <LinkOutlined />, color: '#5f6368' },
    { value: 'file', label: 'Tệp khác', icon: <FileOutlined />, color: '#5f6368' },
];

export const DATE_PRESETS: { key: string; label: string; days: number | 'year' }[] = [
    { key: 'today', label: 'Hôm nay', days: 0 },
    { key: '7d', label: '7 ngày qua', days: 7 },
    { key: '30d', label: '30 ngày qua', days: 30 },
    { key: 'year', label: 'Năm nay', days: 'year' },
];

function isoDate(date: Date): string {
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** First day (`YYYY-MM-DD`) a date preset covers, counted from `now`. */
export function presetFrom(days: number | 'year', now: Date = new Date()): string {
    if (days === 'year') return `${now.getFullYear()}-01-01`;
    const from = new Date(now);
    from.setDate(from.getDate() - days);
    return isoDate(from);
}

function Chip({ label, active, onClear }: { label: string; active: boolean; onClear: () => void }) {
    return (
        <Button
            className={active ? '!border-transparent !bg-[#c2e7ff] !text-[#001d35]' : ''}
            style={{ borderRadius: 8 }}
        >
            {label}
            {active ? (
                <CloseOutlined
                    aria-label={`Bỏ lọc ${label}`}
                    className="text-xs"
                    onClick={(e) => {
                        e.stopPropagation();
                        onClear();
                    }}
                />
            ) : (
                <DownOutlined className="text-xs" />
            )}
        </Button>
    );
}

/** Drive-style filter chips: Loại, Người and Lần sửa đổi, each editing one field of `filters`. */
export default function DriveFilterBar({
    filters,
    onChange,
}: {
    filters: BrowserFilters;
    onChange: (next: BrowserFilters) => void;
}) {
    const [owner, setOwner] = useState(filters.owner ?? '');
    const [ownerOpen, setOwnerOpen] = useState(false);
    const set = (patch: Partial<BrowserFilters>) => onChange({ ...filters, ...patch });

    const typeLabel = TYPE_OPTIONS.find((o) => o.value === filters.type)?.label;
    const typeMenu: MenuProps['items'] = TYPE_OPTIONS.map((o) => ({
        key: o.value,
        icon: (
            <span style={{ color: o.color, fontSize: 16 }} aria-hidden>
                {o.icon}
            </span>
        ),
        label: o.label,
        onClick: () => set({ type: o.value }),
    }));

    const datePreset = DATE_PRESETS.find((p) => !filters.dateTo && filters.dateFrom === presetFrom(p.days));
    const dateLabel = filters.dateFrom || filters.dateTo ? (datePreset?.label ?? 'Tùy chỉnh') : undefined;
    const dateMenu: MenuProps['items'] = DATE_PRESETS.map((p) => ({
        key: p.key,
        label: p.label,
        onClick: () => set({ dateFrom: presetFrom(p.days), dateTo: undefined }),
    }));

    return (
        <div className="flex flex-wrap items-center gap-2" aria-label="Bộ lọc">
            <Dropdown
                menu={{ items: typeMenu, selectable: true, selectedKeys: filters.type ? [filters.type] : [] }}
                trigger={['click']}
            >
                <span>
                    <Chip label={typeLabel ?? 'Loại'} active={!!typeLabel} onClear={() => set({ type: undefined })} />
                </span>
            </Dropdown>
            <Popover
                trigger="click"
                open={ownerOpen}
                onOpenChange={setOwnerOpen}
                content={
                    <Input.Search
                        autoFocus
                        placeholder="Tên đăng nhập"
                        value={owner}
                        onChange={(e) => setOwner(e.target.value)}
                        enterButton="Lọc"
                        onSearch={(value) => {
                            set({ owner: value.trim() || undefined });
                            setOwnerOpen(false);
                        }}
                    />
                }
            >
                <span>
                    <Chip
                        label={filters.owner ? `Người: ${filters.owner}` : 'Người'}
                        active={!!filters.owner}
                        onClear={() => {
                            setOwner('');
                            set({ owner: undefined });
                        }}
                    />
                </span>
            </Popover>
            <Dropdown menu={{ items: dateMenu }} trigger={['click']}>
                <span>
                    <Chip
                        label={dateLabel ?? 'Lần sửa đổi'}
                        active={!!dateLabel}
                        onClear={() => set({ dateFrom: undefined, dateTo: undefined })}
                    />
                </span>
            </Dropdown>
        </div>
    );
}
