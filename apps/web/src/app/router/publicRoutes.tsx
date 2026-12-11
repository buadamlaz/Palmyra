import { type RouteObject, useNavigate, useParams } from "react-router";
import { PublicReceivePage, PublicSharePage } from "../../features/public";
import { RequireSetup } from "../guards/RequireSetup";
import { PublicLayout } from "../layouts/PublicLayout";
import { PATHS } from "./paths";

function PublicShareRoute() {
  const { alias = "" } = useParams();
  const navigate = useNavigate();
  return (
    <PublicSharePage
      // A new alias is a new page: nothing of the previous share carries over.
      key={alias}
      alias={alias}
      onHome={() => {
        void navigate(PATHS.root);
      }}
    />
  );
}

function PublicReceiveRoute() {
  const { alias = "" } = useParams();
  const navigate = useNavigate();
  return (
    <PublicReceivePage
      key={alias}
      alias={alias}
      onHome={() => {
        void navigate(PATHS.root);
      }}
    />
  );
}

/** Pages a visitor opens without an account. */
export const publicRoutes: RouteObject[] = [
  {
    element: <RequireSetup />,
    children: [
      {
        element: <PublicLayout />,
        children: [
          { path: PATHS.publicShare, element: <PublicShareRoute /> },
          { path: PATHS.publicReceive, element: <PublicReceiveRoute /> },
        ],
      },
    ],
  },
];
