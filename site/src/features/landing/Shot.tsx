import type { Screenshot } from "./apps";

export function Shot({ src, alt, width, height }: Screenshot) {
  return (
    <img
      src={src}
      alt={alt}
      width={width}
      height={height}
      loading="lazy"
      className="block h-auto w-full rounded-panel shadow-menu ring-1 ring-line-strong"
    />
  );
}
