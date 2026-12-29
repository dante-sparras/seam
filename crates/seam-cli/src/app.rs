use anyhow::{Context, bail};
use seam_core::{
    Act, AgentName, ComputerId, ComputerName, Effect, Instance, Layout, Look, Obstacle, Permission,
    RealAct, Screenshot, Seen,
};
use seam_ipc::{
    Answer, App, AppReply, AppRequest, Computer, CrossingChange, Endpoint, LayoutChange, Pairing,
    Sharing, ThisComputer, Whereabouts, ask, current_account,
};

const UNREACHABLE: &str = "cannot reach the Seam app on this computer";

pub struct RunningApp(Endpoint<App>);

impl RunningApp {
    pub fn of(instance: &Instance) -> anyhow::Result<Self> {
        Ok(Self(Endpoint::app(instance, &current_account()?)))
    }

    pub async fn computers(&self) -> anyhow::Result<Vec<Computer>> {
        match self.ask(&AppRequest::Computers).await? {
            AppReply::Computers(computers) => Ok(computers),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn this_computer(&self) -> anyhow::Result<(ComputerName, ComputerId)> {
        match self.ask(&AppRequest::ThisComputer).await? {
            AppReply::ThisComputer(ThisComputer { name, id, .. }) => Ok((name, id)),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn whereabouts(&self) -> anyhow::Result<Whereabouts> {
        match self.ask(&AppRequest::Whereabouts).await? {
            AppReply::Whereabouts(whereabouts) => Ok(whereabouts),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn computer(&self, named: &str) -> anyhow::Result<Computer> {
        let id = named.parse::<ComputerId>().ok();
        let is_meant = |computer: &Computer| {
            computer.name.matches_ignoring_case(named) || id == Some(computer.id)
        };
        let mut meant = self.computers().await?.into_iter().filter(is_meant);
        match (meant.next(), meant.next()) {
            (Some(computer), None) => Ok(computer),
            (None, _) => {
                bail!("no paired computer is named {named}. To list them, run: seam computers")
            }
            _ => bail!(
                "more than one paired computer is named {named}. Use the id that `seam computers --json` shows"
            ),
        }
    }

    pub async fn check(
        &self,
        computer: ComputerId,
        permission: Permission,
    ) -> anyhow::Result<Result<(), Obstacle>> {
        let request = AppRequest::Check {
            computer,
            permission,
        };
        match self.ask(&request).await? {
            AppReply::Check(result) => Ok(result),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn screenshot(
        &self,
        computer: ComputerId,
        agent: AgentName,
        monitor: Option<u32>,
    ) -> anyhow::Result<Result<(Screenshot, Vec<u8>), Obstacle>> {
        let request = AppRequest::Screenshot {
            computer,
            agent,
            monitor,
        };
        let Answer { reply, payload, .. } = ask(&self.0, &request).await.context(UNREACHABLE)?;
        match reply {
            AppReply::Screenshot(result) => Ok(result.map(|screenshot| (screenshot, payload))),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn look(
        &self,
        computer: ComputerId,
        agent: AgentName,
        look: Look,
    ) -> anyhow::Result<Result<Seen, Obstacle>> {
        let request = AppRequest::Look {
            computer,
            agent,
            look,
        };
        match self.ask(&request).await? {
            AppReply::Look(result) => Ok(result),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn act(
        &self,
        computer: ComputerId,
        agent: AgentName,
        act: Act,
    ) -> anyhow::Result<Result<Effect, Obstacle>> {
        let request = AppRequest::Act {
            computer,
            agent,
            act,
        };
        match self.ask(&request).await? {
            AppReply::Act(result) => Ok(result),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn use_real_input(
        &self,
        computer: ComputerId,
        agent: AgentName,
        act: RealAct,
        wait_seconds: u8,
    ) -> anyhow::Result<Result<Effect, Obstacle>> {
        let request = AppRequest::UseRealInput {
            computer,
            agent,
            act,
            wait_seconds,
        };
        match self.ask(&request).await? {
            AppReply::Act(result) => Ok(result),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn layout(&self) -> anyhow::Result<Layout> {
        match self.ask(&AppRequest::Layout).await? {
            AppReply::Layout(layout) => Ok(layout),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn change_layout(
        &self,
        change: LayoutChange,
    ) -> anyhow::Result<Result<Layout, String>> {
        match self.ask(&AppRequest::ChangeLayout(change)).await? {
            AppReply::LayoutChanged(changed) => Ok(changed),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn sharing(&self) -> anyhow::Result<Sharing> {
        match self.ask(&AppRequest::Sharing).await? {
            AppReply::Sharing(sharing) => Ok(sharing),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn turn_sharing(&self, is_on: bool) -> anyhow::Result<Result<Sharing, String>> {
        match self.ask(&AppRequest::TurnSharing { is_on }).await? {
            AppReply::SharingTurned(turned) => Ok(turned),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn change_crossing(
        &self,
        change: CrossingChange,
    ) -> anyhow::Result<Result<Sharing, String>> {
        match self.ask(&AppRequest::ChangeCrossing(change)).await? {
            AppReply::SharingTurned(changed) => Ok(changed),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn unpair(&self, computer: ComputerId) -> anyhow::Result<Result<bool, String>> {
        match self.ask(&AppRequest::Unpair { computer }).await? {
            AppReply::Unpaired(result) => Ok(result),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    pub async fn pairing(&self, request: &AppRequest) -> anyhow::Result<Pairing> {
        match self.ask(request).await? {
            AppReply::Pairing(pairing) => Ok(pairing),
            other => bail!("the app gave an unexpected answer: {other:?}"),
        }
    }

    async fn ask(&self, request: &AppRequest) -> anyhow::Result<AppReply> {
        Ok(ask(&self.0, request).await.context(UNREACHABLE)?.reply)
    }
}
