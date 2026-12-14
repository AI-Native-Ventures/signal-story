/** The three steps of giving Signal Story access to the Facebook page, in order. */
export type ConnectStep = 1 | 2 | 3;

/** The page access screen's view model. */
export type ConnectVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /**
   * The step the owner is on. Earlier steps show a tick, this one the orange number, later ones an empty ring. It is 1
   * until the owner has opened the page.
   */
  step: ConnectStep;
};
