import type { BrowserFilters, FilterChip, FilterKey } from './types-admission';

function hasDate(f: BrowserFilters): boolean {
    return Boolean(f.dateFrom) || Boolean(f.dateTo);
}

/** One chip per active filter (type, date range, owner). Empty values are inactive. */
export function buildFilterChips(filters: BrowserFilters): FilterChip[] {
    const chips: FilterChip[] = [];
    if (filters.type) chips.push({ key: 'type', label: `Type: ${filters.type}` });
    if (hasDate(filters)) {
        chips.push({ key: 'date', label: `Date: ${filters.dateFrom || '…'} – ${filters.dateTo || '…'}` });
    }
    if (filters.owner) chips.push({ key: 'owner', label: `Owner: ${filters.owner}` });
    return chips;
}

/** Remove exactly the filter behind a chip. */
export function removeFilter(filters: BrowserFilters, key: FilterKey): BrowserFilters {
    const next = { ...filters };
    if (key === 'type') delete next.type;
    else if (key === 'owner') delete next.owner;
    else {
        delete next.dateFrom;
        delete next.dateTo;
    }
    return next;
}

/**
 * Query string for the URL and history state. Contains filters only; search
 * text is deliberately not a parameter (it is kept in component state and sent
 * in a request body or header).
 */
export function filtersToQuery(filters: BrowserFilters): string {
    const p = new URLSearchParams();
    if (filters.type) p.set('type', filters.type);
    if (filters.dateFrom) p.set('date_from', filters.dateFrom);
    if (filters.dateTo) p.set('date_to', filters.dateTo);
    if (filters.owner) p.set('owner', filters.owner);
    const s = p.toString();
    return s ? `?${s}` : '';
}

/** Body of `POST /api/v1/file/search`: search text and filters travel in the body, never the URL. */
export function searchRequestBody(searchText: string, filters: BrowserFilters): Record<string, string> {
    const body: Record<string, string> = { name: searchText };
    if (filters.type) body.type = filters.type;
    if (filters.dateFrom) body.date_from = filters.dateFrom;
    if (filters.dateTo) body.date_to = filters.dateTo;
    if (filters.owner) body.owner = filters.owner;
    return body;
}

/** URL for the browser location; never includes search text. */
export function browserUrl(path: string, filters: BrowserFilters, _searchText?: string): string {
    return `${path}${filtersToQuery(filters)}`;
}

/** History state for the browser; never includes search text. */
export function browserHistoryState(filters: BrowserFilters, _searchText?: string): { filters: BrowserFilters } {
    return { filters: { ...filters } };
}
