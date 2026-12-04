import { buildFilterChips, removeFilter } from '../lib/browser/filters';
import type { BrowserFilters } from '../lib/browser/types-admission';

interface FilterChipsProps {
    filters: BrowserFilters;
    onChange: (next: BrowserFilters) => void;
}

/** Active search filters as removable chips above the list (Requirement 13.8). */
export default function FilterChips({ filters, onChange }: FilterChipsProps) {
    const chips = buildFilterChips(filters);
    if (chips.length === 0) return null;
    return (
        <ul className="mb-3 flex flex-wrap gap-2" aria-label="Bộ lọc đang áp dụng">
            {chips.map((chip) => (
                <li
                    key={chip.key}
                    className="flex items-center gap-1 rounded-full bg-blue-50 px-3 py-1 text-sm text-blue-800"
                >
                    <span>{chip.label}</span>
                    <button
                        type="button"
                        aria-label={`Remove filter ${chip.label}`}
                        onClick={() => onChange(removeFilter(filters, chip.key))}
                        className="flex h-6 w-6 items-center justify-center rounded-full hover:bg-blue-100"
                    >
                        ×
                    </button>
                </li>
            ))}
        </ul>
    );
}
