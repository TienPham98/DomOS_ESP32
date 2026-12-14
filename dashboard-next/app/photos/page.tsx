"use client";

import { useState, useRef, useCallback, useEffect } from "react";
import { Images, Trash2, Send, CheckCircle2, CloudUpload, RefreshCw, Film } from "lucide-react";
import { PageHeader, EmptyState } from "@/components/dashboard-primitives";
import { Button } from "@/components/ui/button";
import { setBoardPhoto, syncBoardPhotos } from "@/lib/board-api";
import {
  deleteCloudPhoto,
  fetchCloudPhotos,
  uploadCloudPhoto,
} from "@/lib/photo-api";
import type { Photo } from "@/lib/api";

function formatSize(bytes: number): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export default function MyPhotosPage() {
  const [photos, setPhotos] = useState<Photo[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [pushing, setPushing] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const loadPhotosFromBackend = useCallback(async (): Promise<Photo[] | null> => {
    try {
      return await fetchCloudPhotos();
    } catch (e) {
      console.warn("Cloud photos API unavailable:", e);
      setStatusMessage("Error: Cloud backend is unavailable. Please try again shortly.");
    }
    return null;
  }, []);

  useEffect(() => {
    let active = true;
    const controller = new AbortController();
    fetchCloudPhotos(controller.signal)
      .then((list) => {
        if (active) setPhotos(list);
      })
      .catch((e) => {
        if (!active || controller.signal.aborted) return;
        console.warn("Cloud photos API unavailable:", e);
        setStatusMessage("Error: Cloud backend is unavailable. Please try again shortly.");
      });
    return () => {
      active = false;
      controller.abort();
    };
  }, []);

  const handlePushToDevice = async (photo?: Photo) => {
    const target = photo || photos.find((p) => p.id === selected);
    if (!target) return;

    setPushing(true);
    setStatusMessage(`Sending '${target.filename}' to My Photos on device...`);
    try {
      await setBoardPhoto(target.id);
      setStatusMessage(`'${target.filename}' queued in My Photos on the connected board.`);
      setTimeout(() => setStatusMessage(null), 4000);
    } catch (err: unknown) {
      const errorMessage = err instanceof Error ? err.message : "Unknown device error";
      setStatusMessage(`Device Sync Error: ${errorMessage}`);
      setTimeout(() => setStatusMessage(null), 7000);
    } finally {
      setPushing(false);
    }
  };

  const handleSyncAll = async () => {
    setSyncing(true);
    setStatusMessage("Syncing My Photos library to the connected board...");
    try {
      await syncBoardPhotos();
      setStatusMessage("My Photos library sync queued on device (10s auto-rotate).");
      setTimeout(() => setStatusMessage(null), 4000);
    } catch (err: unknown) {
      const errorMessage = err instanceof Error ? err.message : "Unknown device error";
      setStatusMessage(`Device Sync Error: ${errorMessage}`);
      setTimeout(() => setStatusMessage(null), 7000);
    } finally {
      setSyncing(false);
    }
  };

  const handleFiles = useCallback(async (files: FileList | null) => {
    if (!files) return;
    const fileList = Array.from(files).filter((f) => f.type.startsWith("image/"));
    for (const file of fileList) {
      try {
        setStatusMessage(`Uploading '${file.name}'...`);
        await uploadCloudPhoto(file);
        const refreshed = await loadPhotosFromBackend();
        if (refreshed) setPhotos(refreshed);
        try {
          await syncBoardPhotos();
          setStatusMessage(`Uploaded and synced '${file.name}' to My Photos.`);
        } catch {
          setStatusMessage(`Uploaded '${file.name}' to server (board offline, will sync when connected).`);
        }
        setTimeout(() => setStatusMessage(null), 4000);
      } catch (error) {
        setStatusMessage(`Upload Error: ${error instanceof Error ? error.message : "Unknown error"}`);
      }
    }
  }, [loadPhotosFromBackend]);

  const handleDelete = async (id: string) => {
    try {
      await deleteCloudPhoto(id);
      setPhotos((prev) => prev.filter((p) => p.id !== id));
      if (selected === id) setSelected(null);
      try {
        await syncBoardPhotos();
      } catch {
        // Board may be offline; server deletion already succeeded.
      }
    } catch (e) {
      setStatusMessage(`Delete Error: ${e instanceof Error ? e.message : "Unknown error"}`);
    }
  };

  const gifCount = photos.filter((p) => p.media_type === "gif").length;

  return (
    <>
      <PageHeader
        title="My Photos"
        subtitle="Animated GIF & Static Photo Gallery • Stored Separately on Server • Auto-Rotates Every 10s on ESP32"
        badge={`${photos.length} items${gifCount > 0 ? ` • ${gifCount} GIF` : ""}`}
        action={
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="outline" className="gap-2" onClick={handleSyncAll} disabled={syncing}>
              <RefreshCw className={`w-4 h-4 ${syncing ? "animate-spin" : ""}`} />
              {syncing ? "Syncing..." : "Sync to Device"}
            </Button>
            {selected && (
              <Button className="gap-2" onClick={() => handlePushToDevice()} disabled={pushing}>
                <Send className="w-4 h-4" /> {pushing ? "Sending..." : "Show on Device"}
              </Button>
            )}
          </div>
        }
      />

      {statusMessage && (
        <div
          className={`p-4 rounded-xl mb-6 font-medium text-sm border animate-fade-in ${
            statusMessage.startsWith("Error") ||
            statusMessage.startsWith("Upload Error") ||
            statusMessage.startsWith("Delete Error") ||
            statusMessage.startsWith("Device Sync Error")
              ? "bg-red-500/10 text-red-400 border-red-500/20"
              : "bg-cyan-500/10 text-cyan-400 border-cyan-500/20"
          }`}
        >
          {statusMessage}
        </div>
      )}

      {/* Upload Dropzone */}
      <div
        className={`dom-dropzone mb-8 animate-fade-in ${dragging ? "dragging" : ""}`}
        onDragOver={(e) => {
          e.preventDefault();
          setDragging(true);
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragging(false);
          handleFiles(e.dataTransfer.files);
        }}
        onClick={() => inputRef.current?.click()}
      >
        <input
          ref={inputRef}
          type="file"
          accept="image/gif,image/jpeg,image/png,image/*"
          multiple
          className="hidden"
          onChange={(e) => handleFiles(e.target.files)}
        />
        <div className="w-12 h-12 rounded-2xl bg-cyan-500/10 border border-cyan-500/20 text-cyan-400 flex items-center justify-center mb-3">
          <CloudUpload className="w-6 h-6" />
        </div>
        <p className="text-sm font-semibold text-white">Upload Animated GIFs & Photos to My Photos</p>
        <p className="text-xs text-slate-500 mt-1">
          Supports animated GIF (auto-fitted to 320×240 preserving animation) and JPG/PNG (320×240 JPEG Q85).
        </p>
        <p className="text-[11px] text-cyan-400/80 mt-2 font-medium">
          ESP32 My Photos app automatically rotates photos every 10 seconds with full GIF playback.
        </p>
      </div>

      {/* Photos Grid */}
      {photos.length === 0 ? (
        <EmptyState
          icon={Images}
          title="No Photos Uploaded Yet"
          description="Upload animated GIFs or JPG/PNG images above to build your My Photos gallery."
        />
      ) : (
        <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-4">
          {photos.map((photo) => (
            <div
              key={photo.id}
              className={`group relative rounded-2xl border overflow-hidden transition-all duration-300 cursor-pointer ${
                selected === photo.id
                  ? "border-cyan-500 bg-cyan-500/5 shadow-xl shadow-cyan-500/10 ring-2 ring-cyan-500/20"
                  : "border-slate-800/80 bg-slate-900/40 hover:border-slate-700"
              }`}
              onClick={() => {
                setSelected(photo.id);
                handlePushToDevice(photo);
              }}
            >
              {/* Preview Container */}
              <div className="aspect-[4/3] bg-slate-950 relative overflow-hidden flex items-center justify-center">
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={photo.media_type === "gif" ? photo.url : photo.thumbnail_url || photo.url}
                  alt={photo.filename}
                  className="w-full h-full object-cover group-hover:scale-105 transition-transform duration-500"
                />

                {/* Media Type Badge */}
                {photo.media_type === "gif" && (
                  <span className="absolute top-2 left-2 inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-bold tracking-wider uppercase bg-fuchsia-500/90 text-white shadow">
                    <Film className="w-3 h-3" /> GIF
                  </span>
                )}

                {/* Selected Overlay Checkmark */}
                {selected === photo.id && (
                  <div className="absolute inset-0 bg-cyan-950/40 backdrop-blur-[2px] flex items-center justify-center">
                    <CheckCircle2 className="w-10 h-10 text-cyan-400 drop-shadow-md animate-scale-in" />
                  </div>
                )}
              </div>

              {/* Card Footer */}
              <div className="p-3 flex items-center justify-between">
                <div className="min-w-0 flex-1">
                  <p className="text-xs font-semibold text-white truncate">{photo.filename}</p>
                  <p className="text-[10px] text-cyan-400 mt-0.5 font-medium">
                    {photo.width}×{photo.height} • {photo.media_type === "gif" ? "Animated GIF" : "JPEG Q85"}
                    {photo.size > 0 ? ` • ${formatSize(photo.size)}` : ""}
                  </p>
                </div>
                <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
                  <button
                    className="p-1.5 rounded-lg text-slate-400 hover:text-red-400 hover:bg-red-500/10 transition"
                    onClick={(e) => {
                      e.stopPropagation();
                      handleDelete(photo.id);
                    }}
                    title="Delete photo from server"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                  <button
                    className="p-1.5 rounded-lg text-cyan-400 hover:bg-cyan-500/10 transition"
                    onClick={(e) => {
                      e.stopPropagation();
                      handlePushToDevice(photo);
                    }}
                    title="Show photo on device"
                  >
                    <Send className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
