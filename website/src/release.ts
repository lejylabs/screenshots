import changelog from "../../book/src/changelog.md?raw";

const sections = changelog
  .split(/^## /m)
  .slice(1)
  .map((section) => {
    const [version, ...lines] = section.split(/\r?\n/);
    return { version: version.trim(), lines };
  });
// The workflow passes the published version. The changelog can already be one ahead of it.
const wanted = process.env.SHOTLET_VERSION;
const latest = wanted ? sections.find((section) => section.version === wanted) : sections.find((s) => /^\d/.test(s.version));
export const version = wanted || latest?.version;
if (!version) throw new Error("The changelog has no version");

const escape = (text: string) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
/** The main points of the version, with the few marks that the changelog uses. */
export const news = (latest?.lines ?? [])
  .filter((line) => line.startsWith("- "))
  .slice(0, 4)
  .map((line) =>
    escape(line.slice(2))
      .replace(/\*\*(.+?)\*\*/g, "<b>$1</b>")
      .replace(/`(.+?)`/g, "<code>$1</code>")
      .replace(/\[(.+?)\]\((https:.+?)\)/g, '<a href="$2">$1</a>')
      .replace(/\[(.+?)\]\(.+?\)/g, "$1"),
  );
