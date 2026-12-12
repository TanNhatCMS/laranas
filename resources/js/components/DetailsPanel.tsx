import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { apiPost } from '../lib/api';
import { segmentComment } from '../lib/browser/mentions';
import { isFile, type Item } from '../types/models';

export interface CommentView {
    id: number;
    file_id: number;
    user: { id: number; name: string; username: string };
    body: string;
    created_at: string;
    mentions: unknown[];
}

export interface ActivityView {
    id: number;
    action: string;
    causer: { id: number; name: string; username: string } | null;
    created_at: string;
}

/** Comment body with `@username` shown highlighted. */
export function CommentBody({ body }: { body: string }) {
    return (
        <p className="whitespace-pre-wrap break-words text-sm">
            {segmentComment(body).map((s, i) =>
                s.kind === 'mention' ? (
                    <mark key={i} data-mention={s.username} className="rounded bg-blue-100 px-0.5 text-blue-800">
                        {s.text}
                    </mark>
                ) : (
                    <span key={i}>{s.text}</span>
                ),
            )}
        </p>
    );
}

/** Comments of one file with the post form. `onPosted` runs after a successful post (e.g. reload activity). */
export function CommentsSection({ fileId, onPosted }: { fileId: number; onPosted?: () => void }) {
    const [comments, setComments] = useState<CommentView[]>([]);
    const [draft, setDraft] = useState('');
    const [error, setError] = useState<string | null>(null);
    const [sending, setSending] = useState(false);

    const loadComments = useCallback(async () => {
        try {
            const res = await apiPost<{ comments: CommentView[] }>('/api/v1/comments', { file_id: fileId });
            if (res.success) setComments(res.data?.comments ?? []);
            else setError(res.message ?? 'Could not load comments');
        } catch (e) {
            setError(e instanceof Error ? e.message : 'Could not load comments');
        }
    }, [fileId]);

    useEffect(() => {
        setError(null);
        setComments([]);
        void loadComments();
    }, [loadComments]);

    const submit = async (event: FormEvent) => {
        event.preventDefault();
        const body = draft.trim();
        if (body === '' || sending) return;
        setSending(true);
        setError(null);
        try {
            const res = await apiPost('/api/v1/comments/create', { file_id: fileId, body });
            if (res.success) {
                setDraft('');
                await loadComments();
                onPosted?.();
            } else {
                setError(res.message ?? 'Could not post comment');
            }
        } catch (e) {
            setError(e instanceof Error ? e.message : 'Could not post comment');
        } finally {
            setSending(false);
        }
    };

    return (
        <section aria-label="Comments" className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold">Comments</h3>
            {error && (
                <p role="alert" className="text-sm text-red-600">
                    {error}
                </p>
            )}
            {comments.length === 0 ? (
                <p className="text-sm text-gray-500">No comments yet.</p>
            ) : (
                <ul className="flex flex-col gap-2">
                    {comments.map((c) => (
                        <li key={c.id} className="rounded border border-gray-100 p-2">
                            <div className="text-xs text-gray-500">
                                {c.user.name} (@{c.user.username}) · {c.created_at}
                            </div>
                            <CommentBody body={c.body} />
                        </li>
                    ))}
                </ul>
            )}
            <form onSubmit={submit} className="flex flex-col gap-2">
                <textarea
                    aria-label="Add a comment"
                    className="rounded border border-gray-300 p-2 text-sm"
                    rows={3}
                    value={draft}
                    onChange={(e) => setDraft(e.target.value)}
                />
                <button
                    type="submit"
                    disabled={sending || draft.trim() === ''}
                    className="self-end rounded bg-blue-600 px-3 py-1.5 text-sm text-white disabled:opacity-50"
                >
                    Comment
                </button>
            </form>
        </section>
    );
}

interface DetailsPanelProps {
    item: Item;
    onClose: () => void;
}

export default function DetailsPanel({ item, onClose }: DetailsPanelProps) {
    const file = isFile(item);
    const subjectType = file ? 'file' : 'folder';
    const [activities, setActivities] = useState<ActivityView[]>([]);

    const loadActivity = useCallback(async () => {
        try {
            const res = await apiPost<{ activities: ActivityView[] }>('/api/v1/activity', {
                subject_type: subjectType,
                subject_id: item.id,
            });
            if (res.success) setActivities(res.data?.activities ?? []);
        } catch {
            setActivities([]);
        }
    }, [subjectType, item.id]);

    useEffect(() => {
        setActivities([]);
        void loadActivity();
    }, [loadActivity]);

    return (
        <aside
            role="complementary"
            aria-label="Details"
            className="fixed inset-y-0 right-0 z-40 flex w-full max-w-sm flex-col gap-3 overflow-y-auto border-l border-gray-200 bg-white p-4 shadow-lg"
        >
            <div className="flex items-center justify-between">
                <h2 className="truncate text-lg font-semibold">{item.name}</h2>
                <button type="button" className="rounded border border-gray-300 px-2 py-1 text-sm" onClick={onClose}>
                    Close
                </button>
            </div>
            {file && <CommentsSection fileId={item.id} onPosted={() => void loadActivity()} />}
            <section aria-label="Activity" className="flex flex-col gap-2">
                <h3 className="text-sm font-semibold">Activity</h3>
                {activities.length === 0 ? (
                    <p className="text-sm text-gray-500">No activity yet.</p>
                ) : (
                    <ul className="flex flex-col gap-1 text-sm">
                        {activities.map((a) => (
                            <li key={a.id}>
                                <span className="font-medium">{a.causer?.name ?? 'Someone'}</span> {a.action}
                                <span className="ml-1 text-xs text-gray-500">{a.created_at}</span>
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </aside>
    );
}
