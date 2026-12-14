import type { Photo } from "./api";

interface PhotoEnvelope {
  data?: Array<{
    id: string;
    name: string;
    url: string;
    thumbnail_url?: string;
    media_type?: string;
    width?: number;
    height?: number;
    size_bytes?: number;
    created_at: string;
  }>;
  error?: string;
}

async function parseResponse<T>(response: Response): Promise<T> {
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(payload.error ?? payload.detail ?? `Request failed (${response.status})`);
  }
  return payload as T;
}

export async function fetchCloudPhotos(signal?: AbortSignal): Promise<Photo[]> {
  const response = await fetch("/api/photos", { cache: "no-store", signal });
  const payload = await parseResponse<PhotoEnvelope>(response);
  return (payload.data ?? []).map((item) => ({
    id: item.id,
    filename: item.name,
    url: item.url,
    thumbnail_url: item.thumbnail_url,
    media_type: item.media_type === "gif" ? "gif" : "image",
    width: item.width ?? 320,
    height: item.height ?? 240,
    size: item.size_bytes ?? 0,
    created_at: item.created_at,
  }));
}

export async function uploadCloudPhoto(file: File): Promise<void> {
  const form = new FormData();
  form.append("file", file);
  await parseResponse(await fetch("/api/photos", { method: "POST", body: form }));
}

export async function deleteCloudPhoto(id: string): Promise<void> {
  await parseResponse(await fetch(`/api/photos?id=${encodeURIComponent(id)}`, { method: "DELETE" }));
}
