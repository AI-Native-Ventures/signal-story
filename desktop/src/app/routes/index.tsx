import { createFileRoute, useRouter } from "@tanstack/react-router";
import { useCallback } from "react";

import { ssApi } from "@/ss/auth/ssSession";
import { HomeRoute } from "@/ss/shell/HomeRoute";

export const Route = createFileRoute("/")({
  component: SsHomeRoute,
});

/** Signal Story Home: the admin's first page (admin/Main). Colony's home feed no longer lives at "/". */
function SsHomeRoute() {
  const router = useRouter();
  const open = useCallback(
    (path: string) => router.history.push(path),
    [router],
  );
  return <HomeRoute load={ssApi.home} onOpen={open} />;
}
