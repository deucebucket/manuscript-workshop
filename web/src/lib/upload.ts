/** Getting files from a drop or a picker, and sending them to `/api/import/upload`. */
import { ApiError } from './api';

/** A file with the path it had inside a dropped folder. */
export interface UploadItem { file: File; path: string }
export interface UploadResult { upload_id: string; files: { name: string; size: number; kind: string }[] }

/** The part of the (non-standard but universal) FileSystemEntry API this uses. */
export interface EntryLike {
  isFile: boolean;
  isDirectory: boolean;
  name: string;
  file?(ok: (f: File) => void, fail: (e: unknown) => void): void;
  createReader?(): { readEntries(ok: (e: EntryLike[]) => void, fail: (e: unknown) => void): void };
}

/** Most entries read from one drop, so a drop of a huge tree cannot freeze the page. */
export const MAX_DROPPED = 20_000;

/** Every file under `entry`, depth first, with its path. */
export async function walkEntry(entry: EntryLike, prefix: string, out: UploadItem[]): Promise<void> {
  if (out.length >= MAX_DROPPED) return;
  const path = prefix ? `${prefix}/${entry.name}` : entry.name;
  if (entry.isFile && entry.file) {
    const file = await new Promise<File>((ok, fail) => entry.file!(ok, fail));
    out.push({ file, path });
  } else if (entry.isDirectory && entry.createReader) {
    const reader = entry.createReader();
    // readEntries gives at most a batch at a time; ask until it gives none.
    for (;;) {
      const batch = await new Promise<EntryLike[]>((ok, fail) => reader.readEntries(ok, fail));
      if (!batch.length) break;
      for (const child of batch) await walkEntry(child, path, out);
    }
  }
}

/** The files of a drop: folders are walked, plain files taken as they are. */
export async function collectDropped(dt: DataTransfer): Promise<UploadItem[]> {
  const out: UploadItem[] = [];
  const items = [...(dt.items ?? [])];
  const entries = items.map((i) => (typeof i.webkitGetAsEntry === 'function' ? i.webkitGetAsEntry() : null));
  if (entries.length && entries.every(Boolean)) {
    for (const e of entries) await walkEntry(e as unknown as EntryLike, '', out);
  } else {
    for (const f of [...dt.files]) out.push({ file: f, path: f.name });
  }
  return out;
}

/** Files from `<input type=file>`: a folder pick carries `webkitRelativePath`. */
export const fromInput = (files: FileList | File[]): UploadItem[] =>
  [...files].map((file) => ({ file, path: (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name }));

/**
 * One file goes up as the raw body (so a big zip is streamed, not buffered into a
 * form); several go up as multipart parts named by their path.
 */
export function uploadFiles(items: UploadItem[], onProgress: (sent: number, total: number) => void, signal?: AbortSignal): Promise<UploadResult> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    const single = items.length === 1;
    xhr.open('POST', single ? `/api/import/upload?name=${encodeURIComponent(items[0].file.name)}` : '/api/import/upload');
    xhr.upload.onprogress = (e) => e.lengthComputable && onProgress(e.loaded, e.total);
    xhr.onload = () => {
      let body: any = null;
      try { body = JSON.parse(xhr.responseText); } catch { /* not JSON */ }
      if (xhr.status >= 200 && xhr.status < 300 && body?.upload_id) resolve(body as UploadResult);
      else reject(new ApiError(xhr.status, body?.error ?? 'error', uploadMessage(xhr.status, body?.error)));
    };
    xhr.onerror = () => reject(new ApiError(0, 'network', 'The upload could not be sent. Check the connection and try again.'));
    xhr.onabort = () => reject(new ApiError(0, 'aborted', 'Upload cancelled.'));
    signal?.addEventListener('abort', () => xhr.abort());
    if (single) {
      xhr.send(items[0].file);
    } else {
      const form = new FormData();
      for (const it of items) form.append('files', it.file, it.path);
      xhr.send(form);
    }
  });
}

function uploadMessage(status: number, error?: string): string {
  if (status === 413) return 'That is larger than this server accepts. Try fewer files, or add it by link.';
  return error ?? `The upload failed (${status}).`;
}
