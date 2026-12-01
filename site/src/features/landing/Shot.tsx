import type { Screenshot } from "./apps";

export function Shot({ src, alt, width, height }: Screenshot) {
  return (
    <figure className="overflow-hidden rounded-2xl shadow-window ring-1 ring-hl-med">
      <img src={src} alt={alt} width={width} height={height} loading="lazy" className="block h-auto w-full" />
    </figure>
  );
}
