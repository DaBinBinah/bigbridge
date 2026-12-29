// 识别和有效期的测试（src/lib/parse.test.ts、expiry.test.ts）在三个时区各跑一遍。
import { spawnSync } from "node:child_process";

for (const TZ of ["Asia/Shanghai", "America/Los_Angeles", "UTC"]) {
  console.log(`\n时区 ${TZ}`);
  const r = spawnSync(process.execPath, ["--test", "--test-reporter=dot", "src/lib/parse.test.ts", "src/lib/expiry.test.ts"], {
    stdio: "inherit",
    env: { ...process.env, TZ },
  });
  if (r.status) process.exit(r.status);
}
