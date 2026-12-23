// Check escaping before inserting inline markup with set:html.
import { inlineMarkup } from "../src/lib/inline-markup.js";

const cases = [
  ["<script>alert(1)</script>", (o) => !o.includes("<script"), "escapes raw tags"],
  ["**強調**", (o) => o.includes("<strong>強調</strong>"), "renders bold text"],
  ["`code`", (o) => o.includes("<code"), "renders inline code"],
  ["a & b < c", (o) => o.includes("&amp;") && o.includes("&lt;"), "escapes special characters"],
  ["**<b>x</b>**", (o) => o.includes("<strong>&lt;b&gt;") , "escapes text inside bold markers"],
  ['" onmouseover="x', (o) => !o.includes('"'), "escapes quotes that could break out of an attribute"],
];

let bad = 0;
for (const [input, ok, why] of cases) {
  const out = inlineMarkup(input);
  const pass = ok(out);
  if (!pass) bad++;
  console.log(`  ${pass ? "ok  " : "FAIL"} ${why}\n       ${JSON.stringify(out)}`);
}
process.exit(bad ? 1 : 0);
