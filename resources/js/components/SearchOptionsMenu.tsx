import { useState } from 'react';
import type { BrowserFilters } from '../lib/browser/types-admission';

export const FILTER_TYPES = ['document', 'image', 'video', 'audio', 'file', 'link', 'folder'] as const;

interface SearchOptionsMenuProps {
    filters: BrowserFilters;
    onChange: (next: BrowserFilters) => void;
}

function clean(filters: BrowserFilters): BrowserFilters {
    const next: BrowserFilters = {};
    if (filters.type) next.type = filters.type;
    if (filters.dateFrom) next.dateFrom = filters.dateFrom;
    if (filters.dateTo) next.dateTo = filters.dateTo;
    if (filters.owner?.trim()) next.owner = filters.owner.trim();
    return next;
}

/**
 * Single options menu holding the type, date range and owner filters
 * (Requirement 13.7). The search input lives outside it and stays visible.
 */
export default function SearchOptionsMenu({ filters, onChange }: SearchOptionsMenuProps) {
    const [open, setOpen] = useState(false);
    const set = (patch: Partial<BrowserFilters>) => onChange(clean({ ...filters, ...patch }));
    const field = 'w-full rounded-md border border-gray-300 px-2 py-1.5 text-sm';

    return (
        <div className="relative">
            <button
                type="button"
                aria-haspopup="true"
                aria-expanded={open}
                onClick={() => setOpen((v) => !v)}
                className="min-h-[44px] min-w-[44px] rounded-md bg-gray-200 px-3 py-1.5 text-sm md:min-h-0 md:min-w-0"
            >
                Tùy chọn
            </button>
            {open && (
                <div
                    role="menu"
                    className="absolute right-0 z-20 mt-2 w-64 space-y-2 rounded-md border border-gray-200 bg-white p-3 shadow-lg"
                >
                    <label className="block text-xs text-gray-600">
                        Loại
                        <select
                            value={filters.type ?? ''}
                            onChange={(e) => set({ type: e.target.value || undefined })}
                            className={field}
                        >
                            <option value="">Tất cả</option>
                            {FILTER_TYPES.map((t) => (
                                <option key={t} value={t}>
                                    {t}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="block text-xs text-gray-600">
                        Từ ngày
                        <input
                            type="date"
                            value={filters.dateFrom ?? ''}
                            onChange={(e) => set({ dateFrom: e.target.value || undefined })}
                            className={field}
                        />
                    </label>
                    <label className="block text-xs text-gray-600">
                        Đến ngày
                        <input
                            type="date"
                            value={filters.dateTo ?? ''}
                            onChange={(e) => set({ dateTo: e.target.value || undefined })}
                            className={field}
                        />
                    </label>
                    <label className="block text-xs text-gray-600">
                        Chủ sở hữu (username)
                        <input
                            value={filters.owner ?? ''}
                            onChange={(e) => set({ owner: e.target.value || undefined })}
                            className={field}
                        />
                    </label>
                </div>
            )}
        </div>
    );
}
