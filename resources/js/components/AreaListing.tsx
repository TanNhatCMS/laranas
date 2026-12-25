import { useEffect, useState, type ReactNode } from 'react';
import { Alert, Table } from 'antd';
import { apiGet } from '../lib/api';
import Spinner from './Spinner';
import AdminShell from './AdminShell';
import TopMenu from './TopMenu';

interface Paged<Row> {
    data: Row[];
    total?: number;
    per_page?: number;
    current_page?: number;
}

export interface Column<Row> {
    header: string;
    cell: (row: Row) => ReactNode;
}

interface Props<Row extends { id: number | string }> {
    title: string;
    endpoint: string;
    /** Key under `data` that holds the paginator (e.g. `users`). */
    dataKey: string;
    columns: Column<Row>[];
    /** Extra query parameters (filters, sort), re-fetched when they change. */
    params?: Record<string, string | undefined>;
    toolbar?: ReactNode;
    highlightId?: number | string;
    emptyText?: string;
    /** Render inside the Soft UI admin shell (`AdminShell`). */
    soft?: boolean;
    /** Bump to re-fetch the current page (e.g. after creating a row). */
    refreshKey?: number;
    /** Checkbox column (`soft` only). The selection is cleared whenever the rows are fetched again. */
    selection?: {
        selected: number[];
        /** Must be stable between renders (e.g. a state setter). */
        onChange: (ids: number[]) => void;
        isSelectable: (row: Row) => boolean;
        label: (row: Row) => string;
    };
}

/** Read-only listing page: loads one paginated GET endpoint and shows the Envelope `message` on failure. */
export default function AreaListing<Row extends { id: number | string }>({
    title,
    endpoint,
    dataKey,
    columns,
    params,
    toolbar,
    highlightId,
    emptyText = 'Không có dữ liệu.',
    soft = false,
    refreshKey,
    selection,
}: Props<Row>) {
    const [rows, setRows] = useState<Row[]>([]);
    const [page, setPage] = useState(1);
    const [lastPage, setLastPage] = useState(1);
    const [total, setTotal] = useState(0);
    const [pageSize, setPageSize] = useState(25);
    const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState('');
    const paramsKey = JSON.stringify(params ?? {});

    useEffect(() => {
        setPage(1);
    }, [paramsKey]);

    const onSelectionChange = selection?.onChange;
    useEffect(() => {
        onSelectionChange?.([]);
    }, [onSelectionChange, endpoint, paramsKey, page, refreshKey]);

    useEffect(() => {
        let cancelled = false;
        async function load() {
            setIsLoading(true);
            setError('');
            try {
                const res = await apiGet<Record<string, Paged<Row>>>(endpoint, {
                    ...(JSON.parse(paramsKey) as Record<string, string>),
                    page,
                });
                if (cancelled) return;
                if (!res.success) {
                    setRows([]);
                    setError(res.message ?? 'Không tải được dữ liệu.');
                    return;
                }
                const paged = res.data?.[dataKey];
                setRows(paged?.data ?? []);
                const perPage = paged?.per_page ?? 25;
                setPageSize(perPage);
                setTotal(paged?.total ?? 0);
                const last = Math.max(1, Math.ceil((paged?.total ?? 0) / perPage));
                setLastPage(last);
                // Rows can leave the list (e.g. a bulk revoke) and take the last page with them.
                if (page > last) setPage(last);
            } catch (err) {
                if (!cancelled) setError(err instanceof Error ? err.message : 'Không tải được dữ liệu.');
            } finally {
                if (!cancelled) setIsLoading(false);
            }
        }
        void load();
        return () => {
            cancelled = true;
        };
    }, [endpoint, dataKey, paramsKey, page, refreshKey]);

    if (soft) {
        const isHighlighted = (row: Row) => highlightId !== undefined && String(row.id) === String(highlightId);
        return (
            <AdminShell title={title}>
                {error && <Alert type="error" showIcon title={error} style={{ marginBottom: 16 }} />}
                {toolbar && <div className="toolbar">{toolbar}</div>}
                {!error && (
                    <Table<Row>
                        rowKey="id"
                        loading={isLoading}
                        dataSource={rows}
                        columns={columns.map((column) => ({
                            title: column.header,
                            key: column.header,
                            render: (_: unknown, row: Row) => column.cell(row),
                        }))}
                        rowSelection={
                            selection && {
                                selectedRowKeys: selection.selected,
                                onChange: (keys) => selection.onChange(keys.map(Number)),
                                getCheckboxProps: (row) => ({
                                    disabled: isLoading || !selection.isSelectable(row),
                                    'aria-label': selection.label(row),
                                }),
                            }
                        }
                        onRow={(row) =>
                            ({ 'data-highlighted': isHighlighted(row) }) as React.HTMLAttributes<HTMLElement>
                        }
                        locale={{ emptyText }}
                        scroll={{ x: 'max-content' }}
                        pagination={
                            lastPage > 1
                                ? { current: page, pageSize, total, showSizeChanger: false, onChange: setPage }
                                : false
                        }
                    />
                )}
            </AdminShell>
        );
    }

    return (
        <div className="min-h-screen bg-gray-50 pt-16">
            <TopMenu />
            <main className="mx-auto max-w-5xl px-4 py-4">
                <h1 className="mb-4 text-xl font-semibold">{title}</h1>
                {error && <p className="mb-3 rounded bg-red-50 px-3 py-2 text-sm text-red-700">{error}</p>}
                {toolbar && <div className="mb-4 flex flex-wrap gap-3">{toolbar}</div>}
                {isLoading ? (
                    <Spinner />
                ) : (
                    <div className="overflow-x-auto rounded-lg border border-gray-200 bg-white">
                        <table className="w-full text-sm">
                            <thead>
                                <tr className="border-b bg-gray-50 text-left">
                                    {columns.map((column) => (
                                        <th key={column.header} className="px-3 py-2">
                                            {column.header}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row) => (
                                    <tr
                                        key={row.id}
                                        data-highlighted={
                                            highlightId !== undefined && String(row.id) === String(highlightId)
                                        }
                                        className={`border-b last:border-0 ${
                                            highlightId !== undefined && String(row.id) === String(highlightId)
                                                ? 'bg-yellow-50'
                                                : ''
                                        }`}
                                    >
                                        {columns.map((column) => (
                                            <td key={column.header} className="px-3 py-2">
                                                {column.cell(row)}
                                            </td>
                                        ))}
                                    </tr>
                                ))}
                                {rows.length === 0 && (
                                    <tr>
                                        <td colSpan={columns.length} className="px-3 py-6 text-center text-gray-500">
                                            {emptyText}
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                )}
                {lastPage > 1 && (
                    <div className="mt-3 flex items-center gap-3 text-sm">
                        <button
                            type="button"
                            disabled={page <= 1}
                            onClick={() => setPage((p) => p - 1)}
                            className="rounded-md bg-gray-200 px-3 py-1 disabled:opacity-50"
                        >
                            Trước
                        </button>
                        <span>
                            Trang {page} / {lastPage}
                        </span>
                        <button
                            type="button"
                            disabled={page >= lastPage}
                            onClick={() => setPage((p) => p + 1)}
                            className="rounded-md bg-gray-200 px-3 py-1 disabled:opacity-50"
                        >
                            Sau
                        </button>
                    </div>
                )}
            </main>
        </div>
    );
}

export function formatTime(value: unknown): string {
    if (typeof value !== 'string' || value === '') return '—';
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? value : date.toLocaleString('vi-VN');
}
