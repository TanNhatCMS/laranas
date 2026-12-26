import { useCallback, useEffect, useRef, useState } from 'react';
import { apiPost } from './api';

export const CATALOG_PAGE_SIZE = 20;
const SEARCH_DELAY_MS = 300;

/** Danh mục vai trò/quyền của admin: lọc và phân trang ở máy chủ, bỏ qua phản hồi đến muộn. */
export function useAdminCatalog<Row, Kind extends string>(
    resource: 'roles' | 'permissions',
    initialKind: Kind,
    failure: string,
) {
    const [rows, setRows] = useState<Row[]>([]);
    const [total, setTotal] = useState(0);
    const [filter, setFilter] = useState({ search: '', kind: initialKind, page: 1 });
    const [typed, setTyped] = useState('');
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [version, setVersion] = useState(0);
    const latest = useRef(0);

    useEffect(() => {
        const search = typed.trim();
        const timer = setTimeout(
            () => setFilter((f) => (f.search === search ? f : { ...f, search, page: 1 })),
            SEARCH_DELAY_MS,
        );
        return () => clearTimeout(timer);
    }, [typed]);

    const load = useCallback(async () => {
        const request = ++latest.current;
        setLoading(true);
        setError('');
        const res = await apiPost<Record<string, unknown>>(`/api/v1/admin/${resource}`, {
            ...filter,
            per_page: CATALOG_PAGE_SIZE,
        }).catch((err: unknown) => ({
            success: false,
            message: err instanceof Error ? err.message : undefined,
            data: undefined,
        }));
        if (request !== latest.current) return;
        setLoading(false);
        if (!res.success) {
            setError(res.message ?? failure);
            return;
        }
        const loaded = (res.data?.[resource] ?? []) as Row[];
        setRows(loaded);
        setTotal(Number(res.data?.total ?? loaded.length));
        // Xóa dòng cuối của trang cuối: lùi về trang trước.
        if (loaded.length === 0 && filter.page > 1) setFilter((f) => ({ ...f, page: f.page - 1 }));
    }, [resource, filter, failure]);

    useEffect(() => {
        void load();
        return () => {
            latest.current += 1;
        };
    }, [load, version]);

    // Chỉ báo cần tải lại: hàm gọi muộn (sau khi xóa xong) vẫn dùng bộ lọc hiện tại, không phải bộ lọc cũ.
    const reload = useCallback(() => setVersion((v) => v + 1), []);

    return {
        rows,
        total,
        page: filter.page,
        setPage: (page: number) => setFilter((f) => ({ ...f, page })),
        search: typed,
        setSearch: setTyped,
        kind: filter.kind,
        setKind: (kind: Kind) => setFilter((f) => ({ ...f, kind, page: 1 })),
        loading,
        error,
        setError,
        reload,
    };
}
