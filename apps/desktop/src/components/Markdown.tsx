import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { isTauri } from "../api/client";

function openExternal(href: string) {
  if (isTauri) {
    import("@tauri-apps/api/core").then(({ invoke }) => invoke("plugin:opener|open_url", { url: href })).catch(() => window.open(href, "_blank"));
  } else {
    window.open(href, "_blank", "noopener");
  }
}

export function Markdown({ children }: { children: string }) {
  return (
    <div className="prose-tudoli selectable text-[13.5px]">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children }) => (
            <a
              href={href}
              onClick={(e) => {
                e.preventDefault();
                if (href) openExternal(href);
              }}
            >
              {children}
            </a>
          ),
        }}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}

export { openExternal };
