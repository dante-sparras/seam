use anyhow::{Context, bail};
use seam_core::{ComputerId, Instance, Permission};
use seam_ipc::{
    App, AppReply, AppRequest, Check, Computer, Endpoint, Pairing, ask, current_account,
};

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

    pub async fn computer(&self, named: &str) -> anyhow::Result<Computer> {
        let is_meant = |computer: &Computer| {
            computer.name.matches_ignoring_case(named) || computer.id.to_string() == named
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
    ) -> anyhow::Result<Check> {
        let request = AppRequest::Check {
            computer,
            permission,
        };
        match self.ask(&request).await? {
            AppReply::Check(check) => Ok(check),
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
        let answer = ask(&self.0, request).await;
        Ok(answer
            .context("cannot reach the Seam app on this computer")?
            .reply)
    }
}
