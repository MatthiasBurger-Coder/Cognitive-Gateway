use super::*;
use gateway_application::connector_proposals::{
    ConnectorProposalAuthorization, ConnectorProposalDispatchPort,
};

/// An exact, single-use authorization tied to the host that issued it.
pub struct AuthorizedMcpProposal<'a> {
    host: &'a McpConnectorHost,
    dispatch: ConnectorDispatch,
}

impl ConnectorProposalDispatchPort for McpConnectorHost {
    type Authorization<'a> = AuthorizedMcpProposal<'a>;

    fn authorize_proposal(
        &self,
        request: &ConnectorRequest,
    ) -> Result<Self::Authorization<'_>, ConnectorFailure> {
        let context = self.runtime.context(request.correlation.clone());
        let dispatch = self.authorize(request, None, &context)?;
        Ok(AuthorizedMcpProposal {
            host: self,
            dispatch,
        })
    }
}

impl ConnectorProposalAuthorization for AuthorizedMcpProposal<'_> {
    fn validate(&self) -> Result<(), ConnectorFailure> {
        let runtime = &self.host.runtime;
        let request = &self.dispatch.request;
        let failure =
            |error: Error| error.failure(&request.correlation, ConnectorEffect::NotDispatched);
        dispatch_time_remaining(&self.dispatch)?;
        runtime.check_target(&request.target, &request.correlation)?;
        let state = runtime.lock(&runtime.context(request.correlation.clone()))?;
        let (operation, inventory) = runtime
            .prepare(&state, &self.dispatch, None)
            .map_err(failure)?;
        if let WireOperation::Tool { name, arguments } = operation {
            runtime
                .validate_tool(inventory, &name, &arguments)
                .map_err(failure)?;
        }
        drop(state);
        runtime
            .admission
            .validate_current_dispatch(&self.dispatch, None)
    }

    fn invoke(
        self,
        validate_session: &dyn Fn() -> Result<(), ConnectorFailure>,
    ) -> Result<ConnectorObservation, ConnectorFailure> {
        let runtime = &self.host.runtime;
        runtime.dispatch_guarded(
            &self.dispatch,
            None,
            &runtime.context(self.dispatch.request.correlation.clone()),
            Some(&|_| validate_session()),
        )
    }
}
