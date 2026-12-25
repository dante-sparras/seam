use anyhow::{Context, bail};
use seam_ipc::{
    App, AppReply, AppRequest, Computer, Endpoint, Instance, Pairing, ask, current_account,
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
